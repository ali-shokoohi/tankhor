//! Attributed publication history and historical-version rollback forms.
use std::sync::Arc;

use crate::filters;
use admin::{
    application::{
        console_services::ConsoleServices,
        get_publication::{GetPublication, GetPublicationInput},
        rollback::{Rollback, RollbackInput},
    },
    domain::publication::{PublicationCancellationReason, PublicationState},
};
use askama::Template;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use time::format_description::well_known::Rfc3339;

use crate::{
    i18n::ConsoleCatalog,
    security::{CookieSecurityPolicy, CsrfContext, CsrfProtectionState, enforce_csrf_middleware},
};

use super::changes::{
    extract_session_digest, first_field, no_store, parse_form_fields, render_html,
};

#[derive(Clone)]
struct PublicationsState {
    services: ConsoleServices,
    catalog: Arc<ConsoleCatalog>,
    cookies: CookieSecurityPolicy,
}

#[derive(Default, serde::Deserialize)]
struct PublicationQuery {
    lang: Option<String>,
    theme: Option<String>,
    subject: Option<String>,
}

#[derive(Template)]
#[template(path = "console/publication.html")]
struct PublicationTemplate<'a> {
    lang: &'a str,
    dir: &'a str,
    theme: &'a str,
    title: String,
    publication_id: String,
    state: &'a str,
    scheduler: String,
    approver: String,
    executor: &'a str,
    scheduled_at: String,
    executed_at: String,
    reason: &'a str,
    reason_label: String,
    change_id: String,
    approval_id: String,
    revision_id: String,
    reschedules_publication_id: String,
    reschedule_label: String,
}

#[derive(Template)]
#[template(path = "console/version.html")]
struct VersionTemplate<'a> {
    lang: &'a str,
    dir: &'a str,
    theme: &'a str,
    title: String,
    version_id: String,
    subject: String,
    operation: String,
    rollback_action: String,
    rollback_label: String,
    csrf_token: String,
}

/// Builds publication/version detail routes and the CSRF-protected rollback action.
///
/// # Panics
/// Panics if the embedded authoritative console catalog cannot be loaded.
pub fn publications_router(
    services: ConsoleServices,
    csrf: CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    let state = PublicationsState {
        services,
        catalog,
        cookies,
    };
    Router::new()
        .route("/console/publications/{id}", get(handle_publication))
        .route("/console/versions/{id}", get(handle_version))
        .route("/console/versions/{id}/rollback", post(handle_rollback))
        .route_layer(middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(state)
}

async fn handle_publication(
    State(state): State<PublicationsState>,
    Path(id): Path<String>,
    Query(query): Query<PublicationQuery>,
    headers: HeaderMap,
    _csrf: Option<axum::Extension<CsrfContext>>,
) -> Response {
    let locale =
        crate::presentation::resolve_locale(query.lang.as_deref(), &headers, state.cookies);
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let service = GetPublication {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        publications: state.services.publications.as_ref(),
        clock: state.services.clock.as_ref(),
    };
    let Ok(publication) = service
        .execute(GetPublicationInput {
            actor,
            publication: id,
        })
        .await
    else {
        return no_store(StatusCode::NOT_FOUND.into_response());
    };
    let publication_state = match publication.state() {
        PublicationState::Pending => "pending",
        PublicationState::Blocked => "blocked",
        PublicationState::Cancelled => "cancelled",
        PublicationState::Completed => "completed",
    };
    let reason = match publication.cancellation_reason() {
        Some(PublicationCancellationReason::SchedulingAdminRevoked) => "scheduling-admin-revoked",
        Some(PublicationCancellationReason::SchedulingAdminDeactivated) => {
            "scheduling-admin-deactivated"
        }
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged) => {
            "scheduling-admin-epoch-changed"
        }
        None => "",
    };
    let template = PublicationTemplate {
        lang: locale.as_tag(),
        dir: locale.direction().as_str(),
        theme: crate::presentation::resolve_stored_theme(
            query.theme.as_deref(),
            &headers,
            state.cookies,
        )
        .as_str(),
        title: state
            .catalog
            .format(locale, "publication-detail-title", &[])
            .unwrap_or_default(),
        publication_id: publication.id().to_string(),
        state: publication_state,
        scheduler: publication.scheduling_admin_id().to_string(),
        approver: publication.approver_id().to_string(),
        executor: "system_worker",
        scheduled_at: publication
            .scheduled_at()
            .format(&Rfc3339)
            .unwrap_or_default(),
        executed_at: publication
            .completed_at()
            .or(publication.cancelled_at())
            .and_then(|value| value.format(&Rfc3339).ok())
            .unwrap_or_default(),
        reason,
        reason_label: state
            .catalog
            .format(locale, "publication-cancelled-reason", &[])
            .unwrap_or_default(),
        change_id: publication.change_id().to_string(),
        approval_id: publication.approval_id().to_string(),
        revision_id: publication.revision_id().to_string(),
        reschedules_publication_id: if publication.state() == PublicationState::Cancelled {
            publication.id().to_string()
        } else {
            String::new()
        },
        reschedule_label: state
            .catalog
            .format(locale, "publication-reschedule-submit", &[])
            .unwrap_or_default(),
    };
    render_html(StatusCode::OK, &template)
}

async fn handle_version(
    State(state): State<PublicationsState>,
    Path(id): Path<String>,
    Query(query): Query<PublicationQuery>,
    headers: HeaderMap,
    csrf: Option<axum::Extension<CsrfContext>>,
) -> Response {
    let locale =
        crate::presentation::resolve_locale(query.lang.as_deref(), &headers, state.cookies);
    if extract_session_digest(&state.services, state.cookies, &headers)
        .await
        .is_none()
    {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    }
    let Some(subject) = query
        .subject
        .filter(|subject| subject.starts_with("setting:") || subject.starts_with("flag:"))
    else {
        return no_store(StatusCode::UNPROCESSABLE_ENTITY.into_response());
    };
    let csrf_token = csrf
        .and_then(|axum::Extension(context)| {
            String::from_utf8(context.expected_bytes().to_vec()).ok()
        })
        .unwrap_or_default();
    let Ok(operation) = state.services.ids.next_change_id().await else {
        return no_store(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let template = VersionTemplate {
        operation: operation.to_string(),
        lang: locale.as_tag(),
        dir: locale.direction().as_str(),
        theme: crate::presentation::resolve_stored_theme(
            query.theme.as_deref(),
            &headers,
            state.cookies,
        )
        .as_str(),
        title: state
            .catalog
            .format(locale, "version-detail-title", &[])
            .unwrap_or_default(),
        rollback_action: format!("/console/versions/{id}/rollback"),
        version_id: id,
        subject,
        rollback_label: state
            .catalog
            .format(locale, "version-rollback-submit", &[])
            .unwrap_or_default(),
        csrf_token,
    };
    render_html(StatusCode::OK, &template)
}

async fn handle_rollback(
    State(state): State<PublicationsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let fields = parse_form_fields(&body);
    let Some(operation) = first_field(&fields, "operation").and_then(|s| s.parse().ok()) else {
        return no_store(StatusCode::UNPROCESSABLE_ENTITY.into_response());
    };
    let service = Rollback {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        settings: state.services.settings.as_ref(),
        flags: state.services.flags.as_ref(),
        changes: state.services.changes.as_ref(),
        audit: state.services.audit.as_ref(),
        clock: state.services.clock.as_ref(),
        ids: state.services.ids.as_ref(),
    };
    match service
        .execute(RollbackInput {
            operation,
            actor,
            subject: first_field(&fields, "subject")
                .unwrap_or_default()
                .to_owned(),
            historical_version: id,
        })
        .await
    {
        Ok(draft) => no_store(
            (
                StatusCode::SEE_OTHER,
                [(header::LOCATION, format!("/console/changes/{}", draft.id()))],
                Html(String::new()),
            )
                .into_response(),
        ),
        Err(_) => no_store(StatusCode::UNPROCESSABLE_ENTITY.into_response()),
    }
}
