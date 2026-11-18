//! Console change draft review and impact preview handlers (`GET /console/changes/{id}` and `POST /console/changes/{id}/preview`).
//! FR-009, FR-010, FR-033, FR-034, FR-035, FR-036, FR-CON-06, P41,
//! AC-ADM-011, AC-ADM-012, AC-ADM-039, AC-ADM-040, AC-ADM-041, AC-ADM-042, AC-ADM-046.
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::filters;
use admin::{
    application::{
        approve::{Approve, ApproveInput},
        console_services::ConsoleServices,
        get_change::{ChangeDetails, GetChange, GetChangeInput},
        get_change_publications::{GetChangePublications, GetChangePublicationsInput},
        get_publication::{GetPublication, GetPublicationInput},
        get_setting::{GetSetting, GetSettingInput},
        preview::{Preview, PreviewEvidence, PreviewInput},
        publish::{Publish, PublishInput},
        schedule_publish::{SchedulePublish, SchedulePublishInput},
    },
    domain::{
        auth_state::BindingDigest,
        change_preview::PreviewReport,
        change_revision::{ChangeSubject, ChangeValue},
        flag_readiness::{CapabilityEvidenceSource, ReadinessStatus},
        formats::{FormatSet, ImageFormat},
        impact_attempts::{GenerationUnitSnapshot, UnitQueueState},
        impact_cards::CardProjectSnapshot,
        impact_lifetime::LifetimePopulation,
        impact_photos::PhotoAccountSnapshot,
        impact_recovery::PendingRecoverySnapshot,
        impact_uploads::UploadPolicySnapshot,
        publication::{
            PublicationBlockedReason, PublicationCancellationReason, PublicationRequest,
            PublicationState,
        },
        secrets::SecretBytes,
        settings::{SettingKey, SettingValue},
    },
    ports::admin_authenticator::TokenPurpose,
};
use askama::Template;
use axum::{
    Router,
    body::Bytes,
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    locale::Locale,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    i18n::ConsoleCatalog,
    security::{
        CookieKind, CookieSecurityPolicy, CsrfContext, CsrfProtectionState, enforce_csrf_middleware,
    },
};

#[derive(Clone)]
struct ChangesState {
    services: ConsoleServices,
    catalog: Arc<ConsoleCatalog>,
    cookies: CookieSecurityPolicy,
}

#[derive(Debug, Default, serde::Deserialize)]
struct ChangeQuery {
    lang: Option<String>,
    theme: Option<String>,
    viewport: Option<String>,
    publication: Option<String>,
}

#[derive(Template)]
#[template(path = "console/change.html")]
#[allow(clippy::struct_excessive_bools)]
struct ChangePageTemplate<'a> {
    lang: &'a str,
    dir: &'a str,
    theme: &'a str,
    viewport: &'a str,
    title: String,
    heading: String,
    subject_label: String,
    subject_key: String,
    change_id_label: String,
    change_id: String,
    revision_label: String,
    revision_id: String,
    revision_number: u32,
    baseline_label: String,
    baseline_version: String,
    live_value_label: String,
    live_value: String,
    proposed_value_label: String,
    proposed_value: String,
    detail_action: String,
    preview_action: String,
    approve_action: String,
    publish_action: String,
    schedule_action: String,
    approval_id: String,
    approve_label: String,
    publish_label: String,
    schedule_label: String,
    urgent_label: String,
    scheduled_local_label: String,
    zone_label: String,
    csrf_token: String,
    submitted_revision: String,
    viewport_label: String,
    viewport_desktop_label: String,
    viewport_mobile_label: String,
    preview_submit_label: String,
    impact_heading: String,
    impact_none: String,
    has_preview: bool,
    preview_id: String,
    effect_rule: String,
    impact_explanation: String,
    is_lifetime: bool,
    changed_count_label: String,
    changed_count_display: String,
    already_due_count_label: String,
    already_due_count_display: String,
    conflict_error: String,
    has_publication: bool,
    publication_id: String,
    publication_state: String,
    publication_reason: String,
    publication_reason_label: String,
    scheduled_at: String,
    executed_at: String,
    reschedule_label: String,
    blocked_reason: String,
    blocked_label: String,
    rejection_title: String,
    rejection_reason: String,
    unchanged_label: String,
    urgent_checked: bool,
    fragment: bool,
}

/// Builds the `GET /console/changes/{id}` router.
///
/// # Panics
/// Panics if the embedded authoritative Fluent catalog fails to load.
pub fn change_detail_router(services: ConsoleServices, cookies: CookieSecurityPolicy) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/changes/{id}", get(handle_get_change))
        .with_state(ChangesState {
            services,
            catalog,
            cookies,
        })
}

/// Builds the CSRF-protected `POST /console/changes/{id}/preview` router.
///
/// # Panics
/// Panics if the embedded authoritative Fluent catalog fails to load.
pub fn change_preview_router(
    services: ConsoleServices,
    csrf: CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/changes/{id}/preview", post(handle_preview))
        .route_layer(middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(ChangesState {
            services,
            catalog,
            cookies,
        })
}

/// Builds the CSRF-protected review, approval, publication and scheduling routes.
///
/// # Panics
/// Panics if the embedded authoritative console catalog cannot be loaded.
pub fn change_publication_router(
    services: ConsoleServices,
    csrf: CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/changes/{id}/approve", post(handle_approve))
        .route("/console/changes/{id}/publish", post(handle_publish))
        .route(
            "/console/changes/{id}/schedule-publish",
            post(handle_schedule_publish),
        )
        .route_layer(middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(ChangesState {
            services,
            catalog,
            cookies,
        })
}

/// Builds the combined change review and preview router.
pub fn changes_router(
    services: ConsoleServices,
    csrf: CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Router {
    change_detail_router(services.clone(), cookies)
        .merge(change_preview_router(
            services.clone(),
            csrf.clone(),
            cookies,
        ))
        .merge(change_publication_router(services, csrf, cookies))
}

async fn handle_get_change(
    State(state): State<ChangesState>,
    Path(id): Path<String>,
    Query(query): Query<ChangeQuery>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
) -> Response {
    let locale = resolve_locale(query.lang.as_deref(), &headers, state.cookies);
    let theme =
        crate::presentation::resolve_stored_theme(query.theme.as_deref(), &headers, state.cookies)
            .as_str();
    let viewport = resolve_viewport(query.viewport.as_deref());
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let get_change = GetChange {
        uow: state.services.uow.as_ref(),
        admins: state.services.admins.as_ref(),
        sessions: state.services.sessions.as_ref(),
        changes: state.services.changes.as_ref(),
        clock: state.services.clock.as_ref(),
    };
    match get_change
        .execute(GetChangeInput {
            actor: actor.clone(),
            change: id,
        })
        .await
    {
        Ok(details) => {
            let publication = if let Some(publication) = query.publication {
                let service = GetPublication {
                    uow: state.services.uow.as_ref(),
                    sessions: state.services.sessions.as_ref(),
                    admins: state.services.admins.as_ref(),
                    publications: state.services.publications.as_ref(),
                    clock: state.services.clock.as_ref(),
                };
                match service
                    .execute(GetPublicationInput {
                        actor: actor.clone(),
                        publication,
                    })
                    .await
                {
                    Ok(publication) if publication.change_id() == details.id => Some(publication),
                    Ok(_) => return map_change_error(DomainError::validation(ErrorCode::NotFound)),
                    Err(error) => return map_change_error(error),
                }
            } else {
                match blocked_publication(&state, actor.clone(), &details).await {
                    Ok(publication) => publication,
                    Err(error) => return map_change_error(error),
                }
            };
            let live_value = resolve_live_value(&state.services, actor, details.subject).await;
            let csrf_token = csrf
                .and_then(|Extension(ctx)| String::from_utf8(ctx.expected_bytes().to_vec()).ok())
                .unwrap_or_default();
            render_change_page(
                StatusCode::OK,
                &state.catalog,
                locale,
                theme,
                viewport,
                &details,
                &live_value,
                &csrf_token,
                None,
                String::new(),
                publication.as_ref(),
                None,
                is_htmx_request(&headers),
            )
        }
        Err(error) => map_change_error(error),
    }
}

fn publication_redirect(change: &str) -> Response {
    no_store(
        (
            StatusCode::SEE_OTHER,
            [(header::LOCATION, format!("/console/changes/{change}"))],
            Html(String::new()),
        )
            .into_response(),
    )
}

struct PublicationRejection {
    reason_key: &'static str,
    urgent: bool,
    approval_id: Option<String>,
}

const fn readiness_rejection_key(status: ReadinessStatus) -> &'static str {
    match status {
        ReadinessStatus::NotDelivered => "publication-blocked-not-delivered",
        ReadinessStatus::Ready => "publication-blocked-generic",
        ReadinessStatus::Failed => "publication-blocked-failed",
        ReadinessStatus::Unknown => "publication-blocked-unknown",
    }
}

const fn blocked_message_key(reason: PublicationBlockedReason) -> &'static str {
    match reason {
        PublicationBlockedReason::CapabilityNotDelivered => "publication-blocked-not-delivered",
        PublicationBlockedReason::InvalidatedApproval
        | PublicationBlockedReason::StaleBaseline
        | PublicationBlockedReason::EvidenceUnavailable => "publication-blocked-stale",
        PublicationBlockedReason::PrerequisiteUnavailable => "publication-blocked-generic",
    }
}

fn format_key(catalog: &ConsoleCatalog, locale: Locale, key: &str) -> String {
    catalog.format(locale, key, &[]).unwrap_or_default()
}

/// Maps a typed rejection to its Fluent key; `None` means the error is not a publication
/// rejection and keeps its existing status mapping.
fn rejection_reason_key(error: DomainError, subject: ChangeSubject) -> Option<&'static str> {
    match (error.category(), error.code()) {
        (ErrorCategory::Unavailable, ErrorCode::PrerequisiteUnavailable) => Some(match subject {
            ChangeSubject::Flag(key) => readiness_rejection_key(
                CapabilityEvidenceSource::registered()
                    .snapshot()
                    .observation(key)
                    .evidence()
                    .status(),
            ),
            ChangeSubject::Setting(_) => "publication-blocked-generic",
        }),
        (ErrorCategory::Conflict, ErrorCode::StaleRevision) => Some("publication-blocked-stale"),
        (ErrorCategory::Validation, ErrorCode::InvalidValue | ErrorCode::NotFound) => {
            Some("publication-blocked-generic")
        }
        _ => None,
    }
}

async fn blocked_publication(
    state: &ChangesState,
    actor: BindingDigest,
    details: &ChangeDetails,
) -> Result<Option<PublicationRequest>, DomainError> {
    let service = GetChangePublications {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        publications: state.services.publications.as_ref(),
        clock: state.services.clock.as_ref(),
    };
    let publications = service
        .execute(GetChangePublicationsInput {
            actor,
            change: details.id.to_string(),
        })
        .await?;
    let current = details.current.as_ref().map(|revision| revision.id);
    Ok(publications.into_iter().rev().find(|request| {
        request.state() == PublicationState::Blocked && Some(request.revision_id()) == current
    }))
}

/// Re-renders the change page as a localized 422 for a rejected publication request, or maps
/// non-rejection errors (authentication, authorisation, conflicts, internal) as before.
async fn publication_rejection(
    state: &ChangesState,
    actor: BindingDigest,
    id: String,
    error: DomainError,
    context: (&ChangeQuery, &HeaderMap, Option<Extension<CsrfContext>>),
    fields: &BTreeMap<String, Vec<String>>,
) -> Response {
    let (query, headers, csrf) = context;
    let get_change = GetChange {
        uow: state.services.uow.as_ref(),
        admins: state.services.admins.as_ref(),
        sessions: state.services.sessions.as_ref(),
        changes: state.services.changes.as_ref(),
        clock: state.services.clock.as_ref(),
    };
    let details = match get_change
        .execute(GetChangeInput {
            actor: actor.clone(),
            change: id,
        })
        .await
    {
        Ok(details) => details,
        Err(get_error) => return map_change_error(get_error),
    };
    let Some(reason_key) = rejection_reason_key(error, details.subject) else {
        return map_change_error(error);
    };
    let form_lang = first_field(fields, "lang").or(query.lang.as_deref());
    let locale = resolve_locale(form_lang, headers, state.cookies);
    let theme = crate::presentation::resolve_stored_theme(
        first_field(fields, "theme").or(query.theme.as_deref()),
        headers,
        state.cookies,
    )
    .as_str();
    let viewport = resolve_viewport(first_field(fields, "viewport").or(query.viewport.as_deref()));
    let csrf_token = csrf
        .and_then(|Extension(ctx)| String::from_utf8(ctx.expected_bytes().to_vec()).ok())
        .or_else(|| first_field(fields, "csrf_token").map(ToOwned::to_owned))
        .unwrap_or_default();
    let publication = match blocked_publication(state, actor.clone(), &details).await {
        Ok(publication) => publication,
        Err(error) => return map_change_error(error),
    };
    let live_value = resolve_live_value(&state.services, actor, details.subject).await;
    let rejection = PublicationRejection {
        reason_key,
        urgent: first_field(fields, "urgent") == Some("true"),
        approval_id: first_field(fields, "approval_id")
            .filter(|value| value.parse::<kernel::ids::ApprovalId>().is_ok())
            .map(ToOwned::to_owned),
    };
    render_change_page(
        if error.category() == ErrorCategory::Conflict {
            StatusCode::CONFLICT
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        },
        &state.catalog,
        locale,
        theme,
        viewport,
        &details,
        &live_value,
        &csrf_token,
        None,
        String::new(),
        publication.as_ref(),
        Some(&rejection),
        is_htmx_request(headers),
    )
}

async fn handle_approve(
    State(state): State<ChangesState>,
    Path(id): Path<String>,
    Query(query): Query<ChangeQuery>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
    body: Bytes,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let fields = parse_form_fields(&body);
    let service = Approve {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        settings: state.services.settings.as_ref(),
        flags: state.services.flags.as_ref(),
        changes: state.services.changes.as_ref(),
        audit: state.services.audit.as_ref(),
        clock: state.services.clock.as_ref(),
        ids: state.services.ids.as_ref(),
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let actor_for_error = actor.clone();
    match service
        .execute(ApproveInput {
            actor,
            change: id.clone(),
            preview: first_field(&fields, "preview_id")
                .unwrap_or_default()
                .to_owned(),
        })
        .await
    {
        Ok(_) => publication_redirect(&id),
        Err(error) => {
            publication_rejection(
                &state,
                actor_for_error,
                id,
                error,
                (&query, &headers, csrf),
                &fields,
            )
            .await
        }
    }
}

async fn handle_publish(
    State(state): State<ChangesState>,
    Path(id): Path<String>,
    Query(query): Query<ChangeQuery>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
    body: Bytes,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let fields = parse_form_fields(&body);
    if first_field(&fields, "urgent") != Some("true") {
        return publication_rejection(
            &state,
            actor,
            id,
            DomainError::validation(ErrorCode::InvalidValue),
            (&query, &headers, csrf),
            &fields,
        )
        .await;
    }
    let service = Publish {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        settings: state.services.settings.as_ref(),
        flags: state.services.flags.as_ref(),
        changes: state.services.changes.as_ref(),
        publications: state.services.publications.as_ref(),
        audit: state.services.audit.as_ref(),
        clock: state.services.clock.as_ref(),
        ids: state.services.ids.as_ref(),
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let actor_for_error = actor.clone();
    match service
        .execute(PublishInput {
            actor,
            change: id.clone(),
            approval: first_field(&fields, "approval_id")
                .unwrap_or_default()
                .to_owned(),
            urgent: first_field(&fields, "urgent") == Some("true"),
        })
        .await
    {
        Ok(publication) => publication_redirect(&format!("{id}?publication={}", publication.id())),
        Err(error) => {
            publication_rejection(
                &state,
                actor_for_error,
                id,
                error,
                (&query, &headers, csrf),
                &fields,
            )
            .await
        }
    }
}

async fn handle_schedule_publish(
    State(state): State<ChangesState>,
    Path(id): Path<String>,
    Query(query): Query<ChangeQuery>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
    body: Bytes,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let fields = parse_form_fields(&body);
    let service = SchedulePublish {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        settings: state.services.settings.as_ref(),
        flags: state.services.flags.as_ref(),
        changes: state.services.changes.as_ref(),
        publications: state.services.publications.as_ref(),
        audit: state.services.audit.as_ref(),
        clock: state.services.clock.as_ref(),
        ids: state.services.ids.as_ref(),

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let actor_for_error = actor.clone();
    match service
        .execute(SchedulePublishInput {
            actor,
            change: id.clone(),
            approval: first_field(&fields, "approval_id")
                .unwrap_or_default()
                .to_owned(),
            local_time: first_field(&fields, "scheduled_local")
                .unwrap_or_default()
                .to_owned(),
            zone: first_field(&fields, "zone").map(ToOwned::to_owned),
            reschedules: first_field(&fields, "reschedules_publication_id")
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned),
        })
        .await
    {
        Ok(publication) => publication_redirect(&format!("{id}?publication={}", publication.id())),
        Err(error) => {
            publication_rejection(
                &state,
                actor_for_error,
                id,
                error,
                (&query, &headers, csrf),
                &fields,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn handle_preview(
    State(state): State<ChangesState>,
    Path(id): Path<String>,
    Query(query): Query<ChangeQuery>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
    body: Bytes,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return no_store((StatusCode::UNAUTHORIZED, Html(String::new())).into_response());
    };
    let fields = parse_form_fields(&body);
    let form_lang = first_field(&fields, "lang").or(query.lang.as_deref());
    let locale = resolve_locale(form_lang, &headers, state.cookies);
    let theme =
        crate::presentation::resolve_stored_theme(query.theme.as_deref(), &headers, state.cookies)
            .as_str();
    let viewport = resolve_viewport(first_field(&fields, "viewport").or(query.viewport.as_deref()));
    let submitted_revision = first_field(&fields, "revision")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let csrf_token = csrf
        .and_then(|Extension(ctx)| String::from_utf8(ctx.expected_bytes().to_vec()).ok())
        .or_else(|| first_field(&fields, "csrf_token").map(ToOwned::to_owned))
        .unwrap_or_default();

    let get_change = GetChange {
        uow: state.services.uow.as_ref(),
        admins: state.services.admins.as_ref(),
        sessions: state.services.sessions.as_ref(),
        changes: state.services.changes.as_ref(),
        clock: state.services.clock.as_ref(),
    };
    let details = match get_change
        .execute(GetChangeInput {
            actor: actor.clone(),
            change: id.clone(),
        })
        .await
    {
        Ok(details) => details,
        Err(error) => return map_change_error(error),
    };

    let now = state
        .services
        .clock
        .now()
        .await
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let evidence = default_preview_evidence(details.subject, now);
    let preview = Preview {
        uow: state.services.uow.as_ref(),
        sessions: state.services.sessions.as_ref(),
        admins: state.services.admins.as_ref(),
        settings: state.services.settings.as_ref(),
        flags: state.services.flags.as_ref(),
        changes: state.services.changes.as_ref(),
        audit: state.services.audit.as_ref(),
        clock: state.services.clock.as_ref(),
        ids: state.services.ids.as_ref(),
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    match preview
        .execute(PreviewInput {
            actor: actor.clone(),
            change: id.clone(),
            revision: submitted_revision.clone(),
            evidence,
        })
        .await
    {
        Ok(_) => {
            let refreshed = match get_change
                .execute(GetChangeInput {
                    actor: actor.clone(),
                    change: id,
                })
                .await
            {
                Ok(details) => details,
                Err(error) => return map_change_error(error),
            };
            let live_value = resolve_live_value(&state.services, actor, refreshed.subject).await;
            render_change_page(
                StatusCode::OK,
                &state.catalog,
                locale,
                theme,
                viewport,
                &refreshed,
                &live_value,
                &csrf_token,
                None,
                String::new(),
                None,
                None,
                is_htmx_request(&headers),
            )
        }
        Err(error)
            if error.category() == ErrorCategory::Conflict
                || error.code() == ErrorCode::StaleRevision =>
        {
            let conflict_msg = state
                .catalog
                .format(locale, "change-preview-conflict", &[])
                .unwrap_or_default();
            let live_value = resolve_live_value(&state.services, actor, details.subject).await;
            render_change_page(
                StatusCode::CONFLICT,
                &state.catalog,
                locale,
                theme,
                viewport,
                &details,
                &live_value,
                &csrf_token,
                Some(submitted_revision),
                conflict_msg,
                None,
                None,
                is_htmx_request(&headers),
            )
        }
        Err(error) => map_change_error(error),
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn render_change_page(
    status: StatusCode,
    catalog: &ConsoleCatalog,
    locale: Locale,
    theme: &str,
    viewport: &str,
    details: &ChangeDetails,
    live_value: &str,
    csrf_token: &str,
    preserved_revision: Option<String>,
    conflict_error: String,
    publication: Option<&PublicationRequest>,
    rejection: Option<&PublicationRejection>,
    fragment: bool,
) -> Response {
    let (subject_key, subject_label_key) = match details.subject {
        ChangeSubject::Setting(key) => (
            key.as_str().to_owned(),
            format!("setting-{}-label", key.as_str()),
        ),
        ChangeSubject::Flag(key) => (key.as_str().to_owned(), key.as_str().to_owned()),
    };
    let subject_label = catalog
        .format(locale, &subject_label_key, &[])
        .unwrap_or_else(|_| subject_key.clone());
    let (revision_id, revision_number, proposed_value) = details.current.as_ref().map_or_else(
        || (String::new(), 0, String::new()),
        |rev| {
            (
                rev.id.to_string(),
                rev.number,
                format_change_value(rev.value),
            )
        },
    );
    let submitted_revision = preserved_revision.unwrap_or_else(|| revision_id.clone());

    let (
        has_preview,
        preview_id,
        effect_rule,
        impact_explanation,
        is_lifetime,
        changed_count_display,
        already_due_count_display,
    ) = details.preview.as_ref().map_or_else(
        || {
            (
                false,
                String::new(),
                String::new(),
                String::new(),
                false,
                String::new(),
                String::new(),
            )
        },
        |report| format_preview_summary(catalog, locale, details.subject, report),
    );

    let publication_state = publication.map_or("none", |request| match request.state() {
        PublicationState::Pending => "pending",
        PublicationState::Blocked => "blocked",
        PublicationState::Cancelled => "cancelled",
        PublicationState::Completed => "completed",
    });
    let publication_reason = publication
        .and_then(PublicationRequest::cancellation_reason)
        .map_or("", |reason| match reason {
            PublicationCancellationReason::SchedulingAdminRevoked => "scheduling-admin-revoked",
            PublicationCancellationReason::SchedulingAdminDeactivated => {
                "scheduling-admin-deactivated"
            }
            PublicationCancellationReason::SchedulingAdminEpochChanged => {
                "scheduling-admin-epoch-changed"
            }
        });
    let publication_reason_label = if publication_reason.is_empty() {
        String::new()
    } else {
        catalog
            .format(locale, "publication-cancelled-reason", &[])
            .unwrap_or_default()
    };
    let blocked = publication
        .filter(|request| request.state() == PublicationState::Blocked)
        .and_then(PublicationRequest::blocked_reason);
    let format_instant = |value: Option<OffsetDateTime>| {
        value
            .and_then(|instant| instant.format(&Rfc3339).ok())
            .unwrap_or_default()
    };

    let template = ChangePageTemplate {
        lang: locale.as_tag(),
        dir: locale.direction().as_str(),
        theme,
        viewport,
        title: catalog
            .format(locale, "change-page-title", &[])
            .unwrap_or_default(),
        heading: catalog
            .format(locale, "change-page-heading", &[])
            .unwrap_or_default(),
        subject_label,
        subject_key,
        change_id_label: catalog
            .format(locale, "change-id-label", &[])
            .unwrap_or_default(),
        change_id: details.id.to_string(),
        revision_label: catalog
            .format(locale, "change-revision-label", &[])
            .unwrap_or_default(),
        revision_id,
        revision_number,
        baseline_label: catalog
            .format(locale, "change-baseline-label", &[])
            .unwrap_or_default(),
        baseline_version: details.baseline_version.to_string(),
        live_value_label: catalog
            .format(locale, "change-live-value-label", &[])
            .unwrap_or_default(),
        live_value: live_value.to_owned(),
        proposed_value_label: catalog
            .format(locale, "change-proposed-value-label", &[])
            .unwrap_or_default(),
        proposed_value,
        detail_action: format!("/console/changes/{}", details.id),
        preview_action: format!("/console/changes/{}/preview", details.id),
        approve_action: format!("/console/changes/{}/approve", details.id),
        publish_action: format!("/console/changes/{}/publish", details.id),
        schedule_action: format!("/console/changes/{}/schedule-publish", details.id),
        approval_id: rejection
            .and_then(|rejected| rejected.approval_id.clone())
            .or_else(|| {
                details
                    .approval
                    .as_ref()
                    .map(|approval| approval.id().to_string())
            })
            .unwrap_or_default(),
        approve_label: catalog
            .format(locale, "change-approve-submit", &[])
            .unwrap_or_default(),
        publish_label: catalog
            .format(locale, "change-publish-submit", &[])
            .unwrap_or_default(),
        schedule_label: catalog
            .format(locale, "change-schedule-submit", &[])
            .unwrap_or_default(),
        urgent_label: catalog
            .format(locale, "change-publish-urgent", &[])
            .unwrap_or_default(),
        scheduled_local_label: catalog
            .format(locale, "change-scheduled-local", &[])
            .unwrap_or_default(),
        zone_label: catalog
            .format(locale, "change-scheduled-zone", &[])
            .unwrap_or_default(),
        csrf_token: csrf_token.to_owned(),
        submitted_revision,
        viewport_label: catalog
            .format(locale, "change-viewport-label", &[])
            .unwrap_or_default(),
        viewport_desktop_label: catalog
            .format(locale, "change-viewport-desktop", &[])
            .unwrap_or_default(),
        viewport_mobile_label: catalog
            .format(locale, "change-viewport-mobile", &[])
            .unwrap_or_default(),
        preview_submit_label: catalog
            .format(locale, "change-preview-submit", &[])
            .unwrap_or_default(),
        impact_heading: catalog
            .format(locale, "change-impact-heading", &[])
            .unwrap_or_default(),
        impact_none: catalog
            .format(locale, "change-impact-none", &[])
            .unwrap_or_default(),
        has_preview,
        preview_id,
        effect_rule,
        impact_explanation,
        is_lifetime,
        changed_count_label: catalog
            .format(locale, "change-count-changed-label", &[])
            .unwrap_or_default(),
        changed_count_display,
        already_due_count_label: catalog
            .format(locale, "change-count-already-due-label", &[])
            .unwrap_or_default(),
        already_due_count_display,
        conflict_error,
        has_publication: publication.is_some(),
        publication_id: publication.map_or_else(String::new, |request| request.id().to_string()),
        publication_state: publication_state.to_owned(),
        publication_reason: publication_reason.to_owned(),
        publication_reason_label,
        scheduled_at: format_instant(publication.map(PublicationRequest::scheduled_at)),
        executed_at: format_instant(publication.and_then(PublicationRequest::completed_at)),
        reschedule_label: catalog
            .format(locale, "publication-reschedule-submit", &[])
            .unwrap_or_default(),
        blocked_reason: blocked
            .map_or("", PublicationBlockedReason::as_str)
            .to_owned(),
        blocked_label: blocked.map_or_else(String::new, |reason| {
            format_key(catalog, locale, blocked_message_key(reason))
        }),
        rejection_title: rejection.map_or_else(String::new, |_| {
            format_key(catalog, locale, "publication-error-title")
        }),
        rejection_reason: rejection.map_or_else(String::new, |rejected| {
            format_key(catalog, locale, rejected.reason_key)
        }),
        unchanged_label: format_key(catalog, locale, "publication-unchanged"),
        urgent_checked: rejection.is_some_and(|rejected| rejected.urgent),
        fragment,
    };
    let mut response = render_html(status, &template);
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("HX-Request"));
    response
}

fn is_htmx_request(headers: &HeaderMap) -> bool {
    headers
        .get("hx-request")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn format_preview_summary(
    catalog: &ConsoleCatalog,
    locale: Locale,
    subject: ChangeSubject,
    report: &PreviewReport,
) -> (bool, String, String, String, bool, String, String) {
    let rule = report.effect_rule().as_str().to_owned();
    let explanation_key = match subject {
        ChangeSubject::Setting(
            SettingKey::BuyerTempPhotoDays | SettingKey::StudioTempUploadDays,
        ) => {
            if rule.starts_with("no-existing-expiry-reduction") {
                "change-lifetime-non-destructive"
            } else {
                "change-lifetime-original-upload"
            }
        }
        ChangeSubject::Setting(SettingKey::StudioAutoDraftDays) => {
            if rule.starts_with("no-existing-expiry-reduction") {
                "change-lifetime-non-destructive"
            } else {
                "change-lifetime-last-activity"
            }
        }
        ChangeSubject::Setting(SettingKey::StudioMaxCards) => "change-preserve-cards",
        ChangeSubject::Setting(SettingKey::BuyerMaxPermanentPhotos) => "change-preserve-photos",
        ChangeSubject::Setting(
            SettingKey::UploadMaxMb
            | SettingKey::UploadMinShortestEdgePx
            | SettingKey::UploadFormats,
        ) => "change-preserve-uploads",
        ChangeSubject::Setting(SettingKey::GenerationMaxAttempts) => "change-preserve-attempts",
        ChangeSubject::Setting(SettingKey::AccountRecoveryDays) => "change-preserve-recovery",
        ChangeSubject::Flag(_) => "change-flag-not-delivered",
    };
    let explanation = catalog
        .format(locale, explanation_key, &[])
        .unwrap_or_default();

    let is_lifetime = matches!(
        subject,
        ChangeSubject::Setting(
            SettingKey::BuyerTempPhotoDays
                | SettingKey::StudioTempUploadDays
                | SettingKey::StudioAutoDraftDays
        )
    );
    let unknown_text = catalog
        .format(locale, "change-count-unknown", &[])
        .unwrap_or_default();
    let changed_display = if is_lifetime {
        report
            .evidence()
            .first()
            .and_then(admin::domain::change_preview::PopulationEvidence::known_count)
            .map_or_else(|| unknown_text.clone(), |count| count.to_string())
    } else {
        String::new()
    };
    let already_due_display = if is_lifetime {
        report
            .evidence()
            .get(1)
            .and_then(admin::domain::change_preview::PopulationEvidence::known_count)
            .map_or_else(|| unknown_text, |count| count.to_string())
    } else {
        String::new()
    };

    (
        true,
        report.id().to_string(),
        rule,
        explanation,
        is_lifetime,
        changed_display,
        already_due_display,
    )
}

fn default_preview_evidence(subject: ChangeSubject, now: OffsetDateTime) -> PreviewEvidence {
    match subject {
        ChangeSubject::Setting(
            SettingKey::BuyerTempPhotoDays
            | SettingKey::StudioTempUploadDays
            | SettingKey::StudioAutoDraftDays,
        ) => PreviewEvidence::Lifetime(LifetimePopulation::Unavailable),
        ChangeSubject::Setting(SettingKey::StudioMaxCards) => {
            PreviewEvidence::Card(CardProjectSnapshot::new(0, false))
        }
        ChangeSubject::Setting(SettingKey::BuyerMaxPermanentPhotos) => {
            PreviewEvidence::Photo(PhotoAccountSnapshot::new(0))
        }
        ChangeSubject::Setting(
            SettingKey::UploadMaxMb
            | SettingKey::UploadMinShortestEdgePx
            | SettingKey::UploadFormats,
        ) => PreviewEvidence::Upload(UploadPolicySnapshot::new(15, 512, FormatSet::all())),
        ChangeSubject::Setting(SettingKey::GenerationMaxAttempts) => PreviewEvidence::Attempt(
            GenerationUnitSnapshot::new(UnitQueueState::PreviouslyQueued, 3),
        ),
        ChangeSubject::Setting(SettingKey::AccountRecoveryDays) => {
            PreviewEvidence::Recovery(PendingRecoverySnapshot::new(now))
        }
        ChangeSubject::Flag(_) => PreviewEvidence::None,
    }
}

async fn resolve_live_value(
    services: &ConsoleServices,
    actor: BindingDigest,
    subject: ChangeSubject,
) -> String {
    match subject {
        ChangeSubject::Setting(key) => {
            let get_setting = GetSetting {
                uow: services.uow.as_ref(),
                admins: services.admins.as_ref(),
                sessions: services.sessions.as_ref(),
                settings: services.settings.as_ref(),
                clock: services.clock.as_ref(),
            };
            get_setting
                .execute(GetSettingInput {
                    actor,
                    key: key.as_str().to_owned(),
                })
                .await
                .map_or_else(
                    |_| String::new(),
                    |summary| format_setting_value(&summary.value),
                )
        }
        ChangeSubject::Flag(key) => {
            use admin::application::list_flags::{ListFlags, ListFlagsInput};
            ListFlags {
                uow: services.uow.as_ref(),
                admins: services.admins.as_ref(),
                sessions: services.sessions.as_ref(),
                flags: services.flags.as_ref(),
                clock: services.clock.as_ref(),
            }
            .execute(ListFlagsInput { actor })
            .await
            .ok()
            .and_then(|list| list.entries.into_iter().find(|entry| entry.key == key))
            .map(|entry| entry.value.to_string())
            .unwrap_or_default()
        }
    }
}

fn format_setting_value(value: &SettingValue) -> String {
    match value {
        SettingValue::Number(n) => n.to_string(),
        SettingValue::Boolean(b) => b.to_string(),
        SettingValue::Formats(formats) => formats
            .formats()
            .into_iter()
            .map(ImageFormat::as_str)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn format_change_value(value: ChangeValue) -> String {
    match value {
        ChangeValue::Number(n) => n.to_string(),
        ChangeValue::Formats(formats) => format_setting_value(&SettingValue::Formats(formats)),
        ChangeValue::Boolean(flag) => flag.to_string(),
    }
}

fn resolve_locale(
    lang_param: Option<&str>,
    headers: &HeaderMap,
    cookies: CookieSecurityPolicy,
) -> Locale {
    if let Some(locale) = lang_param.and_then(|tag| tag.parse::<Locale>().ok()) {
        return locale;
    }
    if let Some(stored) = super::preferences::stored_preferences(headers, cookies) {
        return stored.locale();
    }
    if let Some(accept) = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
    {
        if accept.to_ascii_lowercase().starts_with("en") {
            return Locale::En;
        }
        if accept.to_ascii_lowercase().starts_with("fa") {
            return Locale::Fa;
        }
    }
    Locale::Fa
}

fn resolve_viewport(viewport: Option<&str>) -> &'static str {
    match viewport {
        Some("mobile") => "mobile",
        _ => "desktop",
    }
}

pub(crate) async fn extract_session_digest(
    services: &ConsoleServices,
    cookies: CookieSecurityPolicy,
    headers: &HeaderMap,
) -> Option<BindingDigest> {
    let raw = extract_cookie(headers, CookieKind::AdminSession.cookie_name(cookies))?;
    services
        .authenticator
        .token_digest(TokenPurpose::Session, SecretBytes::new(raw.into_bytes()))
        .await
        .ok()
}

fn extract_cookie(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let (k, v) = pair.trim().split_once('=')?;
        (k.trim() == cookie_name && !v.trim().is_empty()).then(|| v.trim().to_owned())
    })
}

pub(crate) fn parse_form_fields(body: &Bytes) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let Ok(raw) = std::str::from_utf8(body) else {
        return map;
    };
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(k);
        let value = percent_decode(v);
        map.entry(key).or_default().push(value);
    }
    map
}

pub(crate) fn first_field<'a>(
    fields: &'a BTreeMap<String, Vec<String>>,
    key: &str,
) -> Option<&'a str> {
    fields.get(key).and_then(|v| v.first()).map(String::as_str)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        match bytes[idx] {
            b'+' => {
                out.push(b' ');
                idx += 1;
            }
            b'%' if idx + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (from_hex(bytes[idx + 1]), from_hex(bytes[idx + 2])) {
                    out.push((hi << 4) | lo);
                    idx += 3;
                } else {
                    out.push(bytes[idx]);
                    idx += 1;
                }
            }
            byte => {
                out.push(byte);
                idx += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn map_change_error(error: DomainError) -> Response {
    let status = match (error.category(), error.code()) {
        (ErrorCategory::Unauthorised | ErrorCategory::Forbidden, _) => StatusCode::UNAUTHORIZED,
        (_, ErrorCode::NotFound | ErrorCode::InvalidValue) => StatusCode::NOT_FOUND,
        (ErrorCategory::Conflict, _) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    no_store((status, Html(String::new())).into_response())
}

pub(crate) fn render_html<T: Template>(status: StatusCode, template: &T) -> Response {
    let Ok(rendered) = template.render() else {
        return no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    no_store((status, Html(rendered)).into_response())
}

pub(crate) fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_statuses_map_to_their_own_localized_reason() {
        assert_eq!(
            readiness_rejection_key(ReadinessStatus::NotDelivered),
            "publication-blocked-not-delivered"
        );
        assert_eq!(
            readiness_rejection_key(ReadinessStatus::Failed),
            "publication-blocked-failed"
        );
        assert_eq!(
            readiness_rejection_key(ReadinessStatus::Unknown),
            "publication-blocked-unknown"
        );
    }
}
