//! FR-024, FR-CON-37, AC-ADM-024, AC-ADM-025: allowlisted application diagnostics.
//!
//! Only closed targets, event names, categories and codes are ever emitted. Messages, spans,
//! `Debug` values, raw errors and every unlisted field are discarded, and an event whose
//! allowlisted field holds an unlisted value is dropped whole.

use kernel::error::{DomainError, ErrorCategory, ErrorCode};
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

const TARGETS: [&str; 3] = ["provider", "storage", "validation"];
const EVENTS: [&str; 3] = [
    "sms_submission_failed",
    "audit_append_failed",
    "otp_request_rejected",
];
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
}

impl Visit for Collector {
    fn record_str(&mut self, field: &Field, value: &str) {
        let slot = match field.name() {
            "event" => &mut self.event,
            "category" => &mut self.category,
            "code" => &mut self.code,
            _ => return,
        };
        *slot = Some(value.to_owned());
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

fn render(target: &str, collected: &Collector) -> Option<String> {
    let target = TARGETS.iter().find(|allowed| **allowed == target)?;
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
