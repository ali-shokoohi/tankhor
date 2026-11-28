//! Read-only, current-admin audit search with typed filters and keyset pagination.

use std::sync::Arc;

use crate::filters;
use admin::{
    application::search_audit::{AuditSummary, SearchAudit, SearchAuditInput},
    domain::{
        audit::{Actor, AuditAction, Subject},
        secrets::SecretBytes,
    },
    ports::admin_authenticator::TokenPurpose,
};
use askama::Template;
use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    locale::Locale,
};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{ConsoleServices, auth::cookie};
use crate::{i18n::ConsoleCatalog, security::CookieSecurityPolicy};

#[derive(Clone)]
struct AuditState {
    services: ConsoleServices,
    catalog: Arc<ConsoleCatalog>,
    cookies: CookieSecurityPolicy,
}

#[derive(Debug, Default, Deserialize)]
struct AuditQuery {
    lang: Option<String>,
    theme: Option<String>,
    actor: Option<String>,
    action: Option<String>,
    subject: Option<String>,
    from: Option<String>,
    until: Option<String>,
    cursor: Option<String>,
    limit: Option<u16>,
}

#[derive(Debug)]
struct AuditRow {
    id: String,
    actor: String,
    action: String,
    subject: String,
    occurred_at: String,
    reason: String,
    metadata: String,
}

#[derive(Template)]
#[template(path = "console/audit.html")]
struct AuditView {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    heading: String,
    empty: String,
    actor_label: String,
    action_label: String,
    subject_label: String,
    from_label: String,
    until_label: String,
    limit_label: String,
    apply: String,
    next: String,
    actor: String,
    action: String,
    subject: String,
    from: String,
    until: String,
    limit: u16,
    entries: Vec<AuditRow>,
    next_url: String,
}

/// Build the only audit HTTP route. No mutation handler is registered.
///
/// # Panics
/// Panics if the embedded authoritative Fluent catalog cannot be loaded.
pub fn audit_router(services: ConsoleServices, cookies: CookieSecurityPolicy) -> Router {
    let catalog = Arc::new(ConsoleCatalog::load_authoritative().expect("console catalog"));
    Router::new()
        .route("/console/audit", get(handle_audit_search))
        .with_state(AuditState {
            services,
            catalog,
            cookies,
        })
}

async fn handle_audit_search(
    State(state): State<AuditState>,
    headers: HeaderMap,
    Query(query): Query<AuditQuery>,
) -> Response {
    let locale: Locale =
        crate::presentation::resolve_locale(query.lang.as_deref(), &headers, state.cookies);
    let result = async {
        let token = cookie(
            &headers,
            crate::security::CookieKind::AdminSession.cookie_name(state.cookies),
        )
        .ok_or_else(|| DomainError::unauthorised(ErrorCode::AuthenticationRequired))?;
        let actor = state
            .services
            .authenticator
            .token_digest(
                TokenPurpose::Session,
                SecretBytes::new(token.as_bytes().to_vec()),
            )
            .await?;
        (SearchAudit {
            uow: state.services.uow.as_ref(),
            admins: state.services.admins.as_ref(),
            sessions: state.services.sessions.as_ref(),
            audits: state.services.audit.as_ref(),
            clock: state.services.clock.as_ref(),
        })
        .execute(SearchAuditInput {
            actor,
            filter_actor: parse_actor(query.actor.as_deref())?,
            action: parse_action(query.action.as_deref())?,
            subject: parse_subject(query.subject.as_deref())?,
            from: parse_time(query.from.as_deref())?,
            until: parse_time(query.until.as_deref())?,
            cursor: query.cursor.clone(),
            limit: query.limit.unwrap_or(50),
        })
        .await
    }
    .await;

    match result {
        Ok(page) => {
            let limit = query.limit.unwrap_or(50);
            let next_url = page.next.map(|cursor| next_url(&query, &cursor, limit));
            let entries = page
                .entries
                .iter()
                .map(|entry| row(entry, &state.catalog, locale))
                .collect::<Option<Vec<_>>>();
            let rendered = entries.and_then(|entries| {
                AuditView {
                    lang: locale.as_tag(),
                    dir: locale.direction().as_str(),
                    theme: crate::presentation::resolve_stored_theme(
                        query.theme.as_deref(),
                        &headers,
                        state.cookies,
                    )
                    .as_str(),
                    heading: message(&state.catalog, locale, "audit-heading")?,
                    empty: message(&state.catalog, locale, "audit-empty")?,
                    actor_label: message(&state.catalog, locale, "audit-actor-label")?,
                    action_label: message(&state.catalog, locale, "audit-action-label")?,
                    subject_label: message(&state.catalog, locale, "audit-subject-label")?,
                    from_label: message(&state.catalog, locale, "audit-from-label")?,
                    until_label: message(&state.catalog, locale, "audit-until-label")?,
                    limit_label: message(&state.catalog, locale, "audit-limit-label")?,
                    apply: message(&state.catalog, locale, "audit-apply")?,
                    next: message(&state.catalog, locale, "audit-next")?,
                    actor: query.actor.unwrap_or_default(),
                    action: query.action.unwrap_or_default(),
                    subject: query.subject.unwrap_or_default(),
                    from: query.from.unwrap_or_default(),
                    until: query.until.unwrap_or_default(),
                    limit,
                    entries,
                    next_url: next_url.unwrap_or_default(),
                }
                .render()
                .ok()
            });
            match rendered {
                Some(html) => (
                    StatusCode::OK,
                    [(header::CACHE_CONTROL, "no-store")],
                    Html(html),
                )
                    .into_response(),
                None => localized_error(locale, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(error) if error.code() == ErrorCode::InvalidValue => {
            localized_error(locale, StatusCode::UNPROCESSABLE_ENTITY)
        }
        Err(error) if error.category() == ErrorCategory::Unauthorised => {
            localized_error(locale, StatusCode::UNAUTHORIZED)
        }
        Err(_) => localized_error(locale, StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn row(entry: &AuditSummary, catalog: &ConsoleCatalog, locale: Locale) -> Option<AuditRow> {
    let actor = match entry.actor {
        Actor::Admin(actor) => format!("admin:{actor}"),
        Actor::RecoveryCoordinator(actor) => format!("recovery_coordinator:{actor}"),
    };
    let metadata = match &entry.metadata {
        admin::domain::audit::AuditMetadata::Schedule(schedule) => {
            let zone = match &schedule.zone {
                admin::domain::audit::ZoneEvidence::Known(zone) => zone.as_str().to_owned(),
                admin::domain::audit::ZoneEvidence::Unavailable => {
                    message(catalog, locale, "audit-zone-unavailable")?
                }
            };
            format!(
                "{} · {} · {} · {zone}",
                schedule.revision_id,
                schedule.approval_id,
                schedule.scheduled_at.format(&Rfc3339).ok()?
            )
        }
        metadata => format!("{metadata:?}"),
    };
    Some(AuditRow {
        id: entry.id.to_string(),
        actor,
        action: action_name(entry.action).to_owned(),
        subject: match entry.subject {
            Subject::Admin(id) => format!("admin:{id}"),
            Subject::Publication(id) => format!("publication:{id}"),
            Subject::Change(id) => format!("change:{id}"),
        },
        occurred_at: entry.occurred_at.format(&Rfc3339).ok()?,
        reason: entry.reason.as_str().to_owned(),
        metadata,
    })
}

fn parse_actor(value: Option<&str>) -> Result<Option<Actor>, DomainError> {
    value
        .map(|value| {
            let (kind, id) = value.split_once(':').ok_or_else(invalid)?;
            match kind {
                "admin" => id.parse().map(Actor::Admin).map_err(|_| invalid()),
                "recovery_coordinator" => id
                    .parse()
                    .map(Actor::RecoveryCoordinator)
                    .map_err(|_| invalid()),
                _ => Err(invalid()),
            }
        })
        .transpose()
}

fn parse_subject(value: Option<&str>) -> Result<Option<Subject>, DomainError> {
    value
        .map(|value| {
            let (kind, id) = value.split_once(':').ok_or_else(invalid)?;
            match kind {
                "admin" => id.parse().map(Subject::Admin).map_err(|_| invalid()),
                "publication" => id.parse().map(Subject::Publication).map_err(|_| invalid()),
                "change" => id.parse().map(Subject::Change).map_err(|_| invalid()),
                _ => Err(invalid()),
            }
        })
        .transpose()
}

fn parse_action(value: Option<&str>) -> Result<Option<AuditAction>, DomainError> {
    value
        .map(|value| {
            Ok(match value {
                "otp_requested" => AuditAction::OtpRequested,
                "primary_verified" => AuditAction::PrimaryVerified,
                "signed_in" => AuditAction::SignedIn,
                "enrollment_started" => AuditAction::EnrollmentStarted,
                "enrollment_confirmed" => AuditAction::EnrollmentConfirmed,
                "invited" => AuditAction::Invited,
                "recovered" => AuditAction::Recovered,
                "restore_enrollment_granted" => AuditAction::RestoreEnrollmentGranted,
                "maintenance_enrollment_completed" => AuditAction::MaintenanceEnrollmentCompleted,
                "published" => AuditAction::Published,
                "scheduled_cancelled" => AuditAction::ScheduledCancelled,
                "scheduled" => AuditAction::Scheduled,
                "approved" => AuditAction::Approved,
                "rollback_created" => AuditAction::RollbackCreated,
                "foundation_seeded" => AuditAction::FoundationSeeded,
                "draft_saved" => AuditAction::DraftSaved,
                "previewed" => AuditAction::Previewed,
                _ => return Err(invalid()),
            })
        })
        .transpose()
}

fn action_name(action: AuditAction) -> &'static str {
    match action {
        AuditAction::OtpRequested => "otp_requested",
        AuditAction::PrimaryVerified => "primary_verified",
        AuditAction::SignedIn => "signed_in",
        AuditAction::EnrollmentStarted => "enrollment_started",
        AuditAction::EnrollmentConfirmed => "enrollment_confirmed",
        AuditAction::Invited => "invited",
        AuditAction::Recovered => "recovered",
        AuditAction::RestoreEnrollmentGranted => "restore_enrollment_granted",
        AuditAction::MaintenanceEnrollmentCompleted => "maintenance_enrollment_completed",
        AuditAction::Published => "published",
        AuditAction::ScheduledCancelled => "scheduled_cancelled",
        AuditAction::Scheduled => "scheduled",
        AuditAction::Approved => "approved",
        AuditAction::RollbackCreated => "rollback_created",
        AuditAction::FoundationSeeded => "foundation_seeded",
        AuditAction::DraftSaved => "draft_saved",
        AuditAction::Previewed => "previewed",
    }
}

fn parse_time(value: Option<&str>) -> Result<Option<OffsetDateTime>, DomainError> {
    value
        .map(|value| OffsetDateTime::parse(value, &Rfc3339).map_err(|_| invalid()))
        .transpose()
}

fn next_url(query: &AuditQuery, cursor: &str, limit: u16) -> String {
    let fields = [
        ("lang", query.lang.as_deref()),
        ("actor", query.actor.as_deref()),
        ("action", query.action.as_deref()),
        ("subject", query.subject.as_deref()),
        ("from", query.from.as_deref()),
        ("until", query.until.as_deref()),
    ];
    let mut pairs = fields
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| format!("{key}={}", encode_query(value))))
        .collect::<Vec<_>>();
    pairs.push(format!("limit={limit}"));
    pairs.push(format!("cursor={}", encode_query(cursor)));
    format!("/console/audit?{}", pairs.join("&"))
}

fn encode_query(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn message(catalog: &ConsoleCatalog, locale: Locale, key: &str) -> Option<String> {
    catalog.format(locale, key, &[]).ok()
}

fn localized_error(locale: Locale, status: StatusCode) -> Response {
    let message = ConsoleCatalog::load_authoritative()
        .ok()
        .and_then(|catalog| catalog.format(locale, "validation-invalid-value", &[]).ok())
        .unwrap_or_else(|| "Invalid request".to_owned());
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Html(format!(
            "<!doctype html><html lang=\"{}\" dir=\"{}\"><main><p role=\"alert\">{}</p></main></html>",
            locale.as_tag(),
            locale.direction().as_str(),
            message
        )),
    )
        .into_response()
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}
