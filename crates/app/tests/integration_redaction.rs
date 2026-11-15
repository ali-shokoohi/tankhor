use std::sync::{Arc, Mutex};

use app::telemetry::{AllowlistLayer, Source, record_failure};
use kernel::error::{DomainError, ErrorCode};
use tracing_subscriber::{Registry, layer::SubscriberExt};

const CANARIES: [&str; 8] = [
    "+989129990001",
    "731942",
    "sk-canary-api-key",
    "photo-bytes-canary",
    "card-4111-canary",
    "JBSWY3DPEHPK3PXP-canary",
    "otpauth://totp/canary?secret=canary",
    "https://vendor.example.test/send?key=canary",
];

#[derive(Debug)]
struct Hostile {
    phone: &'static str,
    cookie: &'static str,
    body: &'static str,
}

fn capture(run: impl FnOnce()) -> Vec<String> {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&lines);
    let subscriber = Registry::default().with(AllowlistLayer::new(move |line: &str| {
        sink.lock().unwrap().push(line.to_owned());
    }));
    tracing::subscriber::with_default(subscriber, run);
    lines.lock().unwrap().clone()
}

#[test]
fn diagnostics_redact_synthetic_auth_and_payment_canaries() {
    let hostile = Hostile {
        phone: CANARIES[0],
        cookie: CANARIES[2],
        body: CANARIES[3],
    };
    let sql = std::io::Error::other(format!("insert failed for {} {}", CANARIES[0], CANARIES[4]));
    let provider = std::io::Error::other(format!("POST {} code {}", CANARIES[7], CANARIES[1]));
    let captured = capture(|| {
        record_failure(
            Source::Provider,
            "sms_submission_failed",
            DomainError::unavailable(ErrorCode::PrerequisiteUnavailable),
        );
        record_failure(
            Source::Storage,
            "audit_append_failed",
            DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown),
        );
        record_failure(
            Source::Validation,
            "otp_request_rejected",
            DomainError::validation(ErrorCode::InvalidValue),
        );
        tracing::error!(
            target: "provider",
            event = "sms_submission_failed",
            category = CANARIES[1],
            code = CANARIES[2],
            error = ?provider,
            url = CANARIES[7],
            phone = CANARIES[0],
            "provider rejected {} using {}",
            CANARIES[7],
            CANARIES[1],
        );
        tracing::error!(
            target: "storage",
            event = CANARIES[4],
            error = ?sql,
            payment = CANARIES[4],
            photo = CANARIES[3],
            "sql failed {sql}",
        );
        tracing::warn!(
            target: "validation",
            event = "request_rejected",
            request = ?hostile,
            cookie = hostile.cookie,
            totp_secret = CANARIES[5],
            totp_qr = CANARIES[6],
            body = hostile.body,
            phone = hostile.phone,
        );
        tracing::error!(
            target: "reqwest::connect",
            event = "sms_submission_failed",
            url = CANARIES[7],
            "{}",
            CANARIES[0],
        );
        let span = tracing::error_span!("request", cookie = CANARIES[2], body = CANARIES[3]);
        let _entered = span.enter();
        tracing::error!(target: "http", event = "request_failed", detail = CANARIES[6]);
    });
    let output = captured.join("\n");
    for canary in CANARIES {
        assert!(
            !output.contains(canary),
            "canary leaked: {canary}\n{output}"
        );
    }
    assert!(output.contains("category=unavailable code=prerequisite_unavailable"));
    assert!(output.contains("event=sms_submission_failed"));
    assert!(output.contains("category=unknown_commit code=commit_outcome_unknown"));
    assert!(output.contains("category=validation code=invalid_value"));
    assert!(!output.contains("reqwest"));
}
