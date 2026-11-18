//! Flag register and boolean draft routes.
//! FR-017, FR-018, FR-019, FR-020, FR-CON-32, AC-ADM-033/034/035/036.

use std::{str::FromStr, sync::Arc};

use crate::filters;
use admin::{
    application::{
        console_services::ConsoleServices,
        list_flags::{FlagList, FlagSummary, ListFlags, ListFlagsInput},
        save_draft::{SaveDraft, SaveDraftInput},
    },
    domain::{
        audit::ReasonCode,
        auth_state::BindingDigest,
        change_revision::{ChangeSubject, ChangeValue},
        flag::FlagKey,
        secrets::SecretBytes,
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
use kernel::{error::ErrorCode, locale::Locale};
use serde::Deserialize;

use crate::{
    i18n::ConsoleCatalog,
    security::{
        CookieKind, CookieSecurityPolicy, CsrfContext, CsrfProtectionState, enforce_csrf_middleware,
    },
};

#[derive(Clone)]
struct FlagsState {
    services: ConsoleServices,
    catalog: Arc<ConsoleCatalog>,
    cookies: CookieSecurityPolicy,
}

#[derive(Deserialize, Default)]
struct LocaleQuery {
    lang: Option<String>,
    theme: Option<String>,
}

#[derive(Clone)]
struct FlagHistoryRowView {
    version: String,
    state: String,
    actor: String,
    effective_at: String,
}

#[derive(Clone)]
struct FlagRowView {
    key: String,
    state: &'static str,
    state_label: String,
    label: String,
    description: String,
    live_version: String,
    health_label: String,
    health: String,
    result_label: String,
    result: String,
    impact_label: String,
    impact: String,
    blocked: String,
    history_heading: String,
    history: Vec<FlagHistoryRowView>,
}

#[derive(Template)]
#[template(path = "console/flags.html")]
struct FlagsTemplate {
    lang: String,
    dir: String,
    theme: String,
    heading: String,
    intro: String,
    csrf: Option<String>,
    draft_submit: String,
    error: Option<String>,
    rows: Vec<FlagRowView>,
}

/// Protected `GET /console/flags` router.
///
/// # Panics
/// Panics if the embedded authoritative Fluent catalog fails to load.
pub fn flags_list_router(services: ConsoleServices, cookies: CookieSecurityPolicy) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/flags", get(get_flags))
        .with_state(FlagsState {
            services,
            catalog,
            cookies,
        })
}

/// Protected `POST /console/flags/{key}/drafts` router.
///
/// # Panics
/// Panics if the embedded authoritative Fluent catalog fails to load.
pub fn flag_draft_router(
    services: ConsoleServices,
    csrf: CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/flags/{key}/drafts", post(post_flag_draft))
        .route_layer(middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(FlagsState {
            services,
            catalog,
            cookies,
        })
}

async fn get_flags(
    State(state): State<FlagsState>,
    headers: HeaderMap,
    csrf_ext: Option<Extension<CsrfContext>>,
    Query(query): Query<LocaleQuery>,
) -> Response {
    let locale =
        crate::presentation::resolve_locale(query.lang.as_deref(), &headers, state.cookies);
    let theme =
        crate::presentation::resolve_stored_theme(query.theme.as_deref(), &headers, state.cookies);
    let Some(actor) = session_digest(&state, &headers).await else {
        return no_store(StatusCode::UNAUTHORIZED.into_response());
    };
    match list(&state, actor).await {
        Some(list) => render_register(
            &state,
            locale,
            theme.as_str(),
            csrf_token(csrf_ext),
            &list,
            None,
            StatusCode::OK,
        ),
        None => no_store(StatusCode::UNAUTHORIZED.into_response()),
    }
}

async fn post_flag_draft(
    State(state): State<FlagsState>,
    Path(key): Path<String>,
    headers: HeaderMap,
    csrf_ext: Option<Extension<CsrfContext>>,
    Query(query): Query<LocaleQuery>,
    body: Bytes,
) -> Response {
    let form = parse_form(&body);
    let locale = crate::presentation::resolve_locale(
        form.lang.as_deref().or(query.lang.as_deref()),
        &headers,
        state.cookies,
    );
    let theme = crate::presentation::resolve_stored_theme(
        form.theme.as_deref().or(query.theme.as_deref()),
        &headers,
        state.cookies,
    );
    let Some(actor) = session_digest(&state, &headers).await else {
        return no_store(StatusCode::UNAUTHORIZED.into_response());
    };
    let Ok(flag) = FlagKey::from_str(&key) else {
        return no_store(StatusCode::NOT_FOUND.into_response());
    };
    let csrf = csrf_token(csrf_ext);
    let Some(list) = list(&state, actor.clone()).await else {
        return no_store(StatusCode::UNAUTHORIZED.into_response());
    };
    let rejected = |status: StatusCode, message_key: &str| {
        render_register(
            &state,
            locale,
            theme.as_str(),
            csrf.clone(),
            &list,
            Some(msg(&state.catalog, locale, message_key)),
            status,
        )
    };
    let value = match form.value.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => return rejected(StatusCode::UNPROCESSABLE_ENTITY, "flag-draft-invalid"),
    };
    let service = SaveDraft {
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
        .execute(SaveDraftInput {
            actor,
            change: None,
            subject: ChangeSubject::Flag(flag),
            value: ChangeValue::Boolean(value),
            reason: ReasonCode::DraftChange,
            expected_head: None,
            schedule: None,
        })
        .await
    {
        Ok(draft) => redirect_303(&format!("/console/changes/{}", draft.id())),
        Err(err) => match err.code() {
            ErrorCode::AuthenticationRequired => no_store(StatusCode::UNAUTHORIZED.into_response()),
            ErrorCode::NotFound => no_store(StatusCode::NOT_FOUND.into_response()),
            ErrorCode::StaleRevision | ErrorCode::IdempotencyConflict => {
                rejected(StatusCode::CONFLICT, "flag-draft-conflict")
            }
            ErrorCode::InvalidValue => {
                rejected(StatusCode::UNPROCESSABLE_ENTITY, "flag-draft-invalid")
            }
            _ => no_store(StatusCode::SERVICE_UNAVAILABLE.into_response()),
        },
    }
}

async fn list(state: &FlagsState, actor: BindingDigest) -> Option<FlagList> {
    ListFlags {
        uow: state.services.uow.as_ref(),
        admins: state.services.admins.as_ref(),
        sessions: state.services.sessions.as_ref(),
        flags: state.services.flags.as_ref(),
        clock: state.services.clock.as_ref(),
    }
    .execute(ListFlagsInput { actor })
    .await
    .ok()
}

fn render_register(
    state: &FlagsState,
    locale: Locale,
    theme: &str,
    csrf: Option<String>,
    list: &FlagList,
    error: Option<String>,
    status: StatusCode,
) -> Response {
    let catalog = &state.catalog;
    let rows = list
        .entries
        .iter()
        .map(|entry| row_view(catalog, locale, entry))
        .collect();
    let html = FlagsTemplate {
        lang: locale.as_tag().to_owned(),
        dir: locale.direction().as_str().to_owned(),
        theme: theme.to_owned(),
        heading: msg(catalog, locale, "flags-heading"),
        intro: msg(catalog, locale, "flags-intro"),
        csrf,
        draft_submit: msg(catalog, locale, "flag-draft-submit"),
        error,
        rows,
    }
    .render()
    .expect("flags template");
    no_store((status, Html(html)).into_response())
}

fn row_view(catalog: &ConsoleCatalog, locale: Locale, entry: &FlagSummary) -> FlagRowView {
    FlagRowView {
        key: entry.key.as_str().to_owned(),
        state: state_code(entry.value),
        state_label: msg(catalog, locale, state_message(entry.value)),
        label: msg(catalog, locale, &entry.label_key),
        description: msg(catalog, locale, &entry.description_key),
        live_version: entry.live_version.to_string(),
        health_label: msg(catalog, locale, "flag-health-label"),
        health: msg(catalog, locale, "flag-health-not-delivered"),
        result_label: msg(catalog, locale, "flag-result-label"),
        result: msg(catalog, locale, "flag-result-text"),
        impact_label: msg(catalog, locale, "flag-impact-label"),
        impact: msg(catalog, locale, "flag-impact-text"),
        blocked: msg(catalog, locale, "flag-enable-blocked"),
        history_heading: msg(catalog, locale, "flag-history-heading"),
        history: entry
            .history
            .iter()
            .map(|view| FlagHistoryRowView {
                version: view.version.to_string(),
                state: msg(catalog, locale, state_message(view.value)),
                actor: view.actor.to_string(),
                effective_at: view.effective_at.to_string(),
            })
            .collect(),
    }
}

const fn state_code(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

const fn state_message(value: bool) -> &'static str {
    if value {
        "flag-state-on"
    } else {
        "flag-state-off"
    }
}

#[derive(Default)]
struct ParsedForm {
    lang: Option<String>,
    theme: Option<String>,
    value: Option<String>,
}

fn parse_form(body: &Bytes) -> ParsedForm {
    let mut parsed = ParsedForm::default();
    let Ok(text) = std::str::from_utf8(body) else {
        return parsed;
    };
    for pair in text.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "lang" => parsed.lang = Some(value.to_owned()),
            "theme" => parsed.theme = Some(value.to_owned()),
            "value" => parsed.value = Some(value.to_owned()),
            _ => {}
        }
    }
    parsed
}

fn msg(catalog: &ConsoleCatalog, locale: Locale, key: &str) -> String {
    catalog.format(locale, key, &[]).expect("message")
}

async fn session_digest(state: &FlagsState, headers: &HeaderMap) -> Option<BindingDigest> {
    let token = super::auth::cookie(headers, CookieKind::AdminSession.cookie_name(state.cookies))?;
    state
        .services
        .authenticator
        .token_digest(
            TokenPurpose::Session,
            SecretBytes::new(token.as_bytes().to_vec()),
        )
        .await
        .ok()
}

fn csrf_token(csrf_ext: Option<Extension<CsrfContext>>) -> Option<String> {
    csrf_ext
        .and_then(|Extension(context)| String::from_utf8(context.expected_bytes().to_vec()).ok())
}

fn redirect_303(location: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(location).unwrap());
    no_store(response)
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
