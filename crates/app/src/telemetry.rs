//! FR-024, FR-CON-37, AC-ADM-024, AC-ADM-025: allowlisted application diagnostics.
//!
//! Only closed targets, event names, categories, codes and bounded analytics fields are
//! ever emitted. Messages, spans, `Debug` values, raw errors, account handles and every
//! unlisted field are discarded, and an event whose allowlisted field holds an unlisted
//! value is dropped whole.

use std::num::NonZeroU32;

use identity::ports::{AnalyticsEvent, AuthFailure, OriginCategory, ProviderSlot};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, Registry, layer::Context, layer::SubscriberExt};

/// Failure origin; each maps to one allowlisted tracing target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Provider,
    Storage,
    Validation,
}

const TARGETS: [&str; 4] = ["provider", "storage", "validation", "analytics"];
const EVENTS: [&str; 3] = [
    "sms_submission_failed",
    "audit_append_failed",
    "otp_request_rejected",
];
/// PRD §13 committed-fact relay names plus the operational alert raised alongside a
/// provider failure. `account_deleted_final` is deliberately absent: 002 never emits a
/// product-wide final event while owner dispositions are outstanding.
const ANALYTICS_EVENTS: [&str; 8] = [
    "auth_prompt_shown",
    "auth_code_sent",
    "auth_code_failed",
    "auth_completed",
    "auth_cancelled",
    "account_deletion_requested",
    "account_restored",
    "provider_failure_alert",
];
const ANALYTICS_ORIGINS: [&str; 8] = [
    "account_access",
    "tryon",
    "set_aside",
    "permanent_photo",
    "saved",
    "ring_model",
    "sample",
    "create_project",
];
const ANALYTICS_PROVIDERS: [&str; 2] = ["primary", "secondary"];
const ANALYTICS_REASONS: [&str; 3] = ["rejected", "unavailable", "unknown"];
const CATEGORIES: [ErrorCategory; 8] = [
    ErrorCategory::Validation,
    ErrorCategory::Unauthorised,
    ErrorCategory::Forbidden,
    ErrorCategory::Conflict,
    ErrorCategory::Unavailable,
    ErrorCategory::InvalidHandle,
    ErrorCategory::Retryable,
    ErrorCategory::UnknownCommit,
];
const CODES: [ErrorCode; 13] = [
    ErrorCode::InvalidValue,
    ErrorCode::AuthenticationRequired,
    ErrorCode::PermissionDenied,
    ErrorCode::StaleRevision,
    ErrorCode::NotFound,
    ErrorCode::IdempotencyConflict,
    ErrorCode::PrerequisiteUnavailable,
    ErrorCode::SourceExhausted,
    ErrorCode::FinishedTransactionHandle,
    ErrorCode::ForeignTransactionHandle,
    ErrorCode::ReadOnlyTransaction,
    ErrorCode::TransientConflict,
    ErrorCode::CommitOutcomeUnknown,
];

/// Emits one sanitized failure event carrying only the closed event name, category and code.
pub fn record_failure(source: Source, event: &'static str, error: DomainError) {
    let category = error.category().as_str();
    let code = error.code().as_str();
    match source {
        Source::Provider => tracing::error!(target: "provider", event, category, code),
        Source::Storage => tracing::error!(target: "storage", event, category, code),
        Source::Validation => tracing::error!(target: "validation", event, category, code),
    }
}

/// Installs the allowlisted stderr diagnostics as the process-wide subscriber.
pub fn init() {
    let subscriber =
        Registry::default().with(AllowlistLayer::new(|line: &str| eprintln!("{line}")));
    let _ = tracing::subscriber::set_global_default(subscriber);
}

fn origin_field(origin: OriginCategory) -> &'static str {
    match origin {
        OriginCategory::AccountAccess => "account_access",
        OriginCategory::TryOn => "tryon",
        OriginCategory::SetAside => "set_aside",
        OriginCategory::PermanentPhoto => "permanent_photo",
        OriginCategory::Saved => "saved",
        OriginCategory::RingModel => "ring_model",
        OriginCategory::Sample => "sample",
        OriginCategory::CreateProject => "create_project",
    }
}

fn provider_field(provider: ProviderSlot) -> &'static str {
    match provider {
        ProviderSlot::Primary => "primary",
        ProviderSlot::Secondary => "secondary",
    }
}

fn reason_field(reason: AuthFailure) -> &'static str {
    match reason {
        AuthFailure::Rejected => "rejected",
        AuthFailure::Unavailable => "unavailable",
        AuthFailure::Unknown => "unknown",
    }
}

/// Emits one committed PRD §13 fact as a bounded analytics line, and a matching
/// operational alert for a classified provider failure. Account handles are
/// deliberately never relayed: the funnel facts the contract demands (origin category,
/// provider slot, bounded reason, new/returning and the already-disclosed balance)
/// are all closed enumerations or unsigned counts with no identifying material.
pub fn relay_analytics(event: &AnalyticsEvent) {
    match event {
        AnalyticsEvent::AuthPromptShown { origin } => {
            tracing::info!(target: "analytics", event = "auth_prompt_shown", origin = origin_field(*origin));
        }
        AnalyticsEvent::AuthCodeSent { provider } => {
            tracing::info!(target: "analytics", event = "auth_code_sent", provider = provider_field(*provider));
        }
        AnalyticsEvent::AuthCodeFailed { provider, reason } => {
            let (provider, reason) = (provider_field(*provider), reason_field(*reason));
            tracing::info!(target: "analytics", event = "auth_code_failed", provider, reason);
            tracing::info!(target: "analytics", event = "provider_failure_alert", provider, reason);
        }
        AnalyticsEvent::AuthCompleted {
            origin,
            new_account,
            ..
        } => {
            // The `account` handle stays in the durable redacted table, not the relay.
            tracing::info!(target: "analytics", event = "auth_completed", origin = origin_field(*origin), new = if *new_account { "true" } else { "false" });
        }
        AnalyticsEvent::AuthCancelled { origin } => {
            tracing::info!(target: "analytics", event = "auth_cancelled", origin = origin_field(*origin));
        }
        AnalyticsEvent::AccountDeletionRequested { disclosed, .. } => {
            tracing::info!(target: "analytics", event = "account_deletion_requested", disclosed = disclosed.0.to_string());
        }
        AnalyticsEvent::AccountRestored { .. } => {
            tracing::info!(target: "analytics", event = "account_restored");
        }
        // 002 never emits the product-wide final event while owner dispositions are
        // outstanding, and the allowlist above refuses to render it even if a stray
        // row existed; a sweep dispatch is not deletion evidence.
        AnalyticsEvent::AccountDeletedFinal { .. } => (),
    }
}

/// Relays committed analytics since `cursor` as bounded diagnostics and advances the
/// caller-owned cursor over exactly the relayed durable order. A rolled-back record is
/// invisible because the scan reads only committed state through the durable adapter.
///
/// # Errors
/// Propagates transaction or scan failures without advancing the cursor, so a retried
/// pass relays the same page at most once per durable fact.
pub async fn relay_committed(
    uow: &dyn UnitOfWork,
    analytics: &dyn identity::ports::AnalyticsRepository,
    cursor: &mut Option<(time::OffsetDateTime, identity::ports::OperationKey)>,
    page: NonZeroU32,
) -> Result<usize, DomainError> {
    let mut tx = uow.begin(TransactionMode::ReadOnly).await?;
    let rows = analytics.scan(&mut tx, *cursor, page).await?;
    uow.commit(tx).await?;
    let relayed = rows.len();
    for row in rows {
        relay_analytics(&row.event);
        *cursor = Some((row.occurred_at, row.key));
    }
    Ok(relayed)
}

/// Registry layer that renders allowlisted events and ignores spans and everything else.
pub struct AllowlistLayer<F> {
    sink: F,
}

impl<F: Fn(&str) + Send + Sync + 'static> AllowlistLayer<F> {
    #[must_use]
    pub fn new(sink: F) -> Self {
        Self { sink }
    }
}

#[derive(Default)]
struct Collector {
    event: Option<String>,
    category: Option<String>,
    code: Option<String>,
    origin: Option<String>,
    provider: Option<String>,
    reason: Option<String>,
    new: Option<String>,
    disclosed: Option<String>,
}

impl Visit for Collector {
    fn record_str(&mut self, field: &Field, value: &str) {
        let slot = match field.name() {
            "event" => &mut self.event,
            "category" => &mut self.category,
            "code" => &mut self.code,
            "origin" => &mut self.origin,
            "provider" => &mut self.provider,
            "reason" => &mut self.reason,
            "new" => &mut self.new,
            "disclosed" => &mut self.disclosed,
            _ => return,
        };
        *slot = Some(value.to_owned());
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

/// Renders one relayed §13 fact: every bounded field must appear among that event
/// name's allowed columns and hold an allowlisted value, or the whole line drops.
fn render_analytics(event: &str, collected: &Collector) -> Option<String> {
    use std::fmt::Write as _;
    let present = [
        ("origin", &collected.origin),
        ("provider", &collected.provider),
        ("reason", &collected.reason),
        ("new", &collected.new),
        ("disclosed", &collected.disclosed),
    ];
    let allowed: &[&str] = match event {
        "auth_prompt_shown" | "auth_cancelled" => &["origin"],
        "auth_code_sent" => &["provider"],
        "auth_code_failed" | "provider_failure_alert" => &["provider", "reason"],
        "auth_completed" => &["origin", "new"],
        "account_deletion_requested" => &["disclosed"],
        "account_restored" => &[],
        _ => return None,
    };
    for (name, _) in present.iter().filter(|(_, value)| value.is_some()) {
        if !allowed.contains(name) {
            return None;
        }
    }
    let mut line = format!("target=analytics event={event}");
    if let Some(origin) = &collected.origin {
        if !ANALYTICS_ORIGINS.contains(&origin.as_str()) {
            return None;
        }
        let _ = write!(line, " origin={origin}");
    }
    if let Some(provider) = &collected.provider {
        if !ANALYTICS_PROVIDERS.contains(&provider.as_str()) {
            return None;
        }
        let _ = write!(line, " provider={provider}");
    }
    if let Some(reason) = &collected.reason {
        if !ANALYTICS_REASONS.contains(&reason.as_str()) {
            return None;
        }
        let _ = write!(line, " reason={reason}");
    }
    if let Some(new) = &collected.new {
        if new != "true" && new != "false" {
            return None;
        }
        let _ = write!(line, " new={new}");
    }
    if let Some(disclosed) = &collected.disclosed {
        // The already-disclosed balance is a count of tokens, never payment data; any
        // non-digit rendering means the field carried something else entirely.
        if disclosed.is_empty() || !disclosed.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let _ = write!(line, " disclosed={disclosed}");
    }
    Some(line)
}

fn render(target: &str, collected: &Collector) -> Option<String> {
    let target = TARGETS.iter().find(|allowed| **allowed == target)?;
    if *target == "analytics" {
        let event = ANALYTICS_EVENTS
            .iter()
            .find(|allowed| Some(**allowed) == collected.event.as_deref())?;
        return render_analytics(event, collected);
    }
    // Failure diagnostics carry exactly the closed triple and nothing else.
    if collected.origin.is_some()
        || collected.provider.is_some()
        || collected.reason.is_some()
        || collected.new.is_some()
        || collected.disclosed.is_some()
    {
        return None;
    }
    let event = EVENTS
        .iter()
        .find(|allowed| Some(**allowed) == collected.event.as_deref())?;
    let category = CATEGORIES
        .iter()
        .map(|category| category.as_str())
        .find(|allowed| Some(*allowed) == collected.category.as_deref())?;
    let code = CODES
        .iter()
        .map(|code| code.as_str())
        .find(|allowed| Some(*allowed) == collected.code.as_deref())?;
    Some(format!(
        "target={target} event={event} category={category} code={code}"
    ))
}

impl<S, F> Layer<S> for AllowlistLayer<F>
where
    S: Subscriber,
    F: Fn(&str) + Send + Sync + 'static,
{
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut collector = Collector::default();
        event.record(&mut collector);
        if let Some(line) = render(event.metadata().target(), &collector) {
            (self.sink)(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use identity::ports::{AnalyticsEvent, AuthFailure, OriginCategory, ProviderSlot, Tokens};
    use tracing_subscriber::layer::SubscriberExt;

    use super::{AllowlistLayer, Source, record_failure, relay_analytics};
    use kernel::error::DomainError;

    fn captured(run: impl FnOnce()) -> Vec<String> {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        let subscriber =
            tracing_subscriber::Registry::default().with(AllowlistLayer::new(move |line: &str| {
                sink.lock().expect("sink mutex").push(line.to_owned());
            }));
        tracing::subscriber::with_default(subscriber, run);
        Arc::try_unwrap(lines)
            .expect("last sink")
            .into_inner()
            .unwrap()
    }

    #[test]
    fn every_prd_13_fact_renders_only_its_bounded_columns() {
        let events = [
            (
                AnalyticsEvent::AuthPromptShown {
                    origin: OriginCategory::TryOn,
                },
                "target=analytics event=auth_prompt_shown origin=tryon",
            ),
            (
                AnalyticsEvent::AuthCodeSent {
                    provider: ProviderSlot::Primary,
                },
                "target=analytics event=auth_code_sent provider=primary",
            ),
            (
                AnalyticsEvent::AuthCodeFailed {
                    provider: ProviderSlot::Secondary,
                    reason: AuthFailure::Unavailable,
                },
                "target=analytics event=auth_code_failed provider=secondary reason=unavailable",
            ),
            (
                AnalyticsEvent::AuthCompleted {
                    account: kernel::ids::AccountId::try_new(
                        "019a53a0-0000-7000-8000-000000000042".parse().unwrap(),
                    )
                    .unwrap(),
                    origin: OriginCategory::AccountAccess,
                    new_account: false,
                },
                "target=analytics event=auth_completed origin=account_access new=false",
            ),
            (
                AnalyticsEvent::AuthCancelled {
                    origin: OriginCategory::Saved,
                },
                "target=analytics event=auth_cancelled origin=saved",
            ),
            (
                AnalyticsEvent::AccountDeletionRequested {
                    account: kernel::ids::AccountId::try_new(
                        "019a53a0-0000-7000-8000-000000000042".parse().unwrap(),
                    )
                    .unwrap(),
                    disclosed: Tokens(120),
                },
                "target=analytics event=account_deletion_requested disclosed=120",
            ),
            (
                AnalyticsEvent::AccountRestored {
                    account: kernel::ids::AccountId::try_new(
                        "019a53a0-0000-7000-8000-000000000042".parse().unwrap(),
                    )
                    .unwrap(),
                },
                "target=analytics event=account_restored",
            ),
        ];
        for (event, expected) in events {
            let lines = captured(|| relay_analytics(&event));
            assert!(
                lines.iter().any(|line| line == expected),
                "missing bounded relay for {expected}: {lines:?}"
            );
            let rendered = lines.join(" ");
            assert!(
                !rendered.contains("019a53a0"),
                "the account handle must never reach a diagnostics line: {rendered}"
            );
        }
    }

    #[test]
    fn a_classified_provider_failure_raises_exactly_one_operational_alert() {
        let lines = captured(|| {
            relay_analytics(&AnalyticsEvent::AuthCodeFailed {
                provider: ProviderSlot::Primary,
                reason: AuthFailure::Rejected,
            });
        });
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.contains("event=provider_failure_alert"))
                .count(),
            1,
            "the alert must be countable: {lines:?}"
        );
        assert!(lines.iter().any(|line| {
            line == "target=analytics event=provider_failure_alert provider=primary reason=rejected"
        }));
        let silent = captured(|| {
            relay_analytics(&AnalyticsEvent::AuthCodeSent {
                provider: ProviderSlot::Primary,
            });
        });
        assert!(
            !silent
                .iter()
                .any(|line| line.contains("provider_failure_alert")),
            "an accepted send is not a provider failure: {silent:?}"
        );
    }

    #[test]
    fn the_final_event_is_never_relayed_and_off_list_values_drop_whole_lines() {
        let silent = captured(|| {
            relay_analytics(&AnalyticsEvent::AccountDeletedFinal {
                account: kernel::ids::AccountId::try_new(
                    "019a53a0-0000-7000-8000-000000000042".parse().unwrap(),
                )
                .unwrap(),
            });
        });
        assert!(silent.is_empty(), "002 owns no final event: {silent:?}");
        // A hand-forged event carrying an unallowlisted origin value drops whole.
        let forged = captured(|| {
            tracing::info!(target: "analytics", event = "auth_completed", origin = "https://evil", new = "true");
        });
        assert!(
            forged.is_empty(),
            "closed vocabularies are enforced: {forged:?}"
        );
        // Analytics columns on a failure target drop the failure line whole as well.
        let mixed = captured(|| {
            tracing::error!(target: "provider", event = "sms_submission_failed", category = "unavailable", code = "source_exhausted", origin = "tryon");
        });
        assert!(mixed.is_empty(), "{mixed:?}");
        // The unchanged failure channel still renders its closed triple.
        let failure = captured(|| {
            record_failure(
                Source::Provider,
                "sms_submission_failed",
                DomainError::unavailable(kernel::error::ErrorCode::SourceExhausted),
            );
        });
        assert_eq!(
            failure,
            vec!["target=provider event=sms_submission_failed category=unavailable code=source_exhausted".to_owned()]
        );
    }

    #[cfg(feature = "dev-fakes")]
    #[tokio::test]
    #[allow(
        clippy::too_many_lines,
        reason = "relay paging, dedupe and rollback-survival are one observed sequence"
    )]
    async fn the_relay_pages_committed_facts_once_and_survives_rollback() {
        use std::num::NonZeroU32;

        use identity::ports::{AnalyticsRepository, OperationKey};
        use kernel::ports::unit_of_work::{TransactionMode, UnitOfWork};
        use testkit::fakes::{
            identity::{FakeAnalyticsRepository, IdentityWrite},
            store::FakeStore,
            unit_of_work::FakeUnitOfWork,
        };
        use time::{Duration, OffsetDateTime};

        let store = FakeStore::new();
        let uow = FakeUnitOfWork::new(store.clone());
        let analytics = FakeAnalyticsRepository::new(store.clone());
        let now = OffsetDateTime::UNIX_EPOCH;
        for (byte, event) in [
            (
                1u8,
                AnalyticsEvent::AuthPromptShown {
                    origin: OriginCategory::AccountAccess,
                },
            ),
            (
                2,
                AnalyticsEvent::AuthCodeSent {
                    provider: ProviderSlot::Primary,
                },
            ),
            (
                3,
                AnalyticsEvent::AuthCodeFailed {
                    provider: ProviderSlot::Primary,
                    reason: AuthFailure::Unknown,
                },
            ),
        ] {
            let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
            analytics
                .record(
                    &mut tx,
                    OperationKey::new([byte; 32]),
                    now + Duration::SECOND,
                    &event,
                )
                .await
                .unwrap();
            uow.commit(tx).await.unwrap();
        }
        // A staged-but-rolled-back fact must never surface in the relay.
        let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
        analytics
            .record(
                &mut tx,
                OperationKey::new([9; 32]),
                now + Duration::SECOND,
                &AnalyticsEvent::AuthCancelled {
                    origin: OriginCategory::Saved,
                },
            )
            .await
            .unwrap();
        store.fail_identity_write(IdentityWrite::Analytics);
        let staged = analytics
            .record(
                &mut tx,
                OperationKey::new([8; 32]),
                now + Duration::SECOND,
                &AnalyticsEvent::AuthCodeSent {
                    provider: ProviderSlot::Secondary,
                },
            )
            .await;
        assert!(staged.is_err());
        uow.rollback(tx).await.unwrap();

        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        let subscriber =
            tracing_subscriber::Registry::default().with(AllowlistLayer::new(move |line: &str| {
                sink.lock().expect("sink mutex").push(line.to_owned());
            }));
        let guard = tracing::subscriber::set_default(subscriber);
        let mut cursor = None;
        // Page in twos so both a full and a partial page are exercised.
        let first =
            super::relay_committed(&uow, &analytics, &mut cursor, NonZeroU32::new(2).unwrap())
                .await
                .unwrap();
        assert_eq!(first, 2);
        let second =
            super::relay_committed(&uow, &analytics, &mut cursor, NonZeroU32::new(2).unwrap())
                .await
                .unwrap();
        assert_eq!(second, 1);
        assert_eq!(
            super::relay_committed(&uow, &analytics, &mut cursor, NonZeroU32::new(2).unwrap())
                .await
                .unwrap(),
            0,
            "the cursor never rewinds"
        );
        drop(guard);
        let lines = Arc::try_unwrap(lines)
            .expect("last sink")
            .into_inner()
            .unwrap();
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with("target=analytics"))
                .count(),
            4,
            "three facts plus the single provider alert, each relayed exactly once: {lines:?}"
        );
        assert!(!lines.iter().any(|line| line.contains("auth_cancelled")));
        assert!(!lines.iter().any(|line| line.contains("secondary")));
        assert!(
            cursor.is_some(),
            "the worker holds its relay cursor between cycles"
        );
    }
}
