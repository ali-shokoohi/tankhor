//! Separate private maintenance prerequisite: a signed apply grants one fresh factor.
#[path = "../../infra-postgres/tests/support/access_harness.rs"]
mod access;

use access::{CoordinatedAuthenticator, RealAccess, SmsFixture, passkey_response, secret};
use admin::{
    application::{
        enrollment::{
            BeginPasskeyEnrollment, BeginPasskeyEnrollmentInput, BeginTotpEnrollment,
            BeginTotpEnrollmentInput, FinishPasskeyEnrollment, FinishPasskeyEnrollmentInput,
            FinishTotpEnrollment, FinishTotpEnrollmentInput,
        },
        maintenance_otp::{MaintenanceOtp, ProtectedMaintenanceSender},
    },
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, Factor, ReasonCode, Subject},
        auth_state::{AuthBinding, AuthPurpose, BindingDigest},
        secrets::SecretBytes,
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, TokenPurpose},
        admin_repository::RestoreClaim,
        session_store::PendingCheck,
    },
};
use kernel::{error::ErrorCode, ports::clock::Clock};
use std::process::Command;
use testkit::fixtures::{database::ProvisionedDatabaseUrls, maintenance::EnrollmentCounts};
use time::OffsetDateTime;
use tokio::sync::Barrier;
use uuid::Uuid;

const DESTINATION: &str = "+989120000001";

#[derive(serde::Deserialize)]
struct SignedFixture {
    approval_id: Uuid,
    database_instance: Uuid,
    restore_generation: Uuid,
    registry_consumption_id: Uuid,
    target_id: kernel::ids::AdminId,
    coordinator_id: kernel::ids::CoordinatorId,
    identity_binding: String,
    digest: String,
    issued_at: i64,
    expires_at: i64,
}

fn digest(value: &str) -> [u8; 32] {
    assert_eq!(value.len(), 64);
    std::array::from_fn(|i| u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).unwrap())
}

async fn granted(factor: &'static str) -> (ProvisionedDatabaseUrls, RealAccess, RestoreClaim) {
    let name = format!("maintenance_{factor}_{}", std::process::id());
    let db = ProvisionedDatabaseUrls::create_from_env(&name)
        .await
        .unwrap();
    let config = app::config::AppConfig::from_pairs([
        ("TANKHOR_ENV", "development"),
        ("TANKHOR_ADAPTERS", "real"),
    ])
    .unwrap();
    app::migrate::run_migrate(&config, Some(db.migration_url()))
        .await
        .unwrap();
    let output = Command::new(
        std::env::var_os("TANKHOR_TEST_OPERATOR_PYTHON").unwrap_or_else(|| "python3".into()),
    )
    .args([
        "-IB",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/restore_apply_pair.py"
        ),
        env!("CARGO_BIN_EXE_app"),
        factor,
    ])
    .env_clear()
    .env("PATH", std::env::var_os("PATH").unwrap())
    .env("DATABASE_URL", db.runtime_url())
    .env("FIXTURE_MIGRATION_URL", db.migration_url())
    .stderr(std::process::Stdio::inherit())
    .output()
    .unwrap();
    assert!(
        output.status.success(),
        "authenticated fixture grant failed"
    );
    let signed: SignedFixture = serde_json::from_slice(&output.stdout).unwrap();
    let claim = RestoreClaim {
        approval: *signed.approval_id.as_bytes(),
        database: *signed.database_instance.as_bytes(),
        generation: *signed.restore_generation.as_bytes(),
        consumption: *signed.registry_consumption_id.as_bytes(),
        target: signed.target_id,
        coordinator: signed.coordinator_id,
        identity: digest(&signed.identity_binding),
        digest: digest(&signed.digest),
        issued_at: OffsetDateTime::from_unix_timestamp(signed.issued_at).unwrap(),
        expires_at: OffsetDateTime::from_unix_timestamp(signed.expires_at).unwrap(),
    };
    let database = db.connect_fixture().await.unwrap();
    let access = RealAccess::connect(database).await;
    access.clock.set(claim.issued_at + time::Duration::SECOND);
    (db, access, claim)
}

async fn check(
    a: &RealAccess,
    token: SecretBytes,
    binding: AuthBinding,
    purpose: TokenPurpose,
) -> PendingCheck {
    PendingCheck {
        reference: a.authenticator.token_digest(purpose, token).await.unwrap(),
        binding,
        now: a.clock.now().await.unwrap(),
    }
}

async fn primary(a: &RealAccess, claim: &RestoreClaim) -> PendingCheck {
    let sms = SmsFixture::start().await;
    let sender = ProtectedMaintenanceSender::new(claim.clone(), secret(DESTINATION), &sms.primary);
    let otp = MaintenanceOtp {
        uow: &a.uow,
        admins: &a.admins,
        otps: &a.otps,
        rates: &a.rates,
        sessions: &a.sessions,
        audits: &a.audit,
        authenticator: &a.authenticator,
        clock: &a.clock,
        ids: &a.ids,
        policy: &a.policy,
        sender: &sender,
    };
    let browser = BindingDigest::new([5; 32]);
    let origin = BindingDigest::new([6; 32]);
    let mut other = claim.clone();
    other.approval[0] ^= 1;
    assert!(
        otp.request(&other, browser.clone(), origin.clone(), None)
            .await
            .is_err()
    );
    assert!(sms.server.received_requests().await.unwrap().is_empty());
    otp.request(claim, browser.clone(), origin.clone(), None)
        .await
        .unwrap();
    let requests = sms.server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body = std::str::from_utf8(&requests[0].body).unwrap();
    assert!(body.split('&').any(|f| f == "receptor=%2B989120000001"));
    let code = secret(
        body.split('&')
            .find_map(|f| f.strip_prefix("token="))
            .expect("fixture received OTP"),
    );
    let proof = otp
        .verify(claim, browser.clone(), origin.clone(), code.clone())
        .await
        .unwrap();
    assert!(otp.verify(claim, browser, origin, code).await.is_err());
    assert_eq!(proof.binding.target, claim.target);
    assert_eq!(
        proof.binding.purpose,
        AuthPurpose::Maintenance(claim.approval)
    );
    assert_eq!(
        a.database.consumed_maintenance_otps(claim).await.unwrap(),
        1
    );
    check(a, proof.token, proof.binding, TokenPurpose::PrimaryProof).await
}

/// One independent restricted connection and one consistent snapshot per checkpoint.
async fn counts(a: &RealAccess, c: &RestoreClaim, factor: &str, spent: i64, live: i64) {
    let observed = a
        .database
        .maintenance_enrollment_counts(c, factor)
        .await
        .unwrap();
    assert_eq!(
        observed,
        EnrollmentCounts {
            dispositions: 1,
            issued_grants: 1,
            spent_grants: spent,
            credentials: spent,
            matching_live_credentials: spent,
            completion_events: spent,
            full_sessions: 0,
            deactivated_targets: 1,
            live_proofs: live,
            grant_events: 1,
        }
    );
}

async fn completed(a: &RealAccess, c: &RestoreClaim, factor: Factor) {
    let events = a
        .audit_entries(AuditAction::MaintenanceEnrollmentCompleted)
        .await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].actor(), Actor::Admin(c.target));
    assert_eq!(events[0].subject(), Subject::Admin(c.target));
    assert_eq!(events[0].reason(), ReasonCode::AdminRecovery);
    assert_eq!(events[0].metadata(), &AuditMetadata::Factor(factor));
}

#[tokio::test]
async fn approved_maintenance_passkey_finish_is_atomic_and_single_use() {
    let (db, a, c) = granted("passkey").await;
    counts(&a, &c, "passkey", 0, 0).await;
    let begin = BeginPasskeyEnrollment {
        uow: &a.uow,
        admins: &a.admins,
        sessions: &a.sessions,
        audit: &a.audit,
        authenticator: &a.authenticator,
        clock: &a.clock,
        ids: &a.ids,
        policy: &a.policy,
    };
    let input = BeginPasskeyEnrollmentInput {
        proof: primary(&a, &c).await,
    };
    assert!(begin.execute(input.clone()).await.is_err());
    let start = begin.begin_maintenance(input).await.unwrap();
    let input = FinishPasskeyEnrollmentInput {
        proof: check(&a, start.token, start.binding, TokenPurpose::Ceremony).await,
        credential: start.credential,
        response: passkey_response("register", &start.public_options, 0),
    };
    let finish = FinishPasskeyEnrollment {
        uow: &a.uow,
        admins: &a.admins,
        sessions: &a.sessions,
        credentials: &a.credentials,
        audit: &a.audit,
        authenticator: &a.authenticator,
        clock: &a.clock,
        ids: &a.ids,
        policy: &a.policy,
    };
    assert!(finish.execute(input.clone()).await.is_err());
    a.database.install_audit_rejection().await.unwrap();
    assert_eq!(
        finish
            .finish_maintenance(input.clone())
            .await
            .unwrap_err()
            .code(),
        ErrorCode::PrerequisiteUnavailable
    );
    counts(&a, &c, "passkey", 0, 1).await;
    a.database.remove_audit_rejection().await.unwrap();
    let barrier = Barrier::new(2);
    let auth = CoordinatedAuthenticator::passkey_race(&a.authenticator, &barrier);
    let race = FinishPasskeyEnrollment {
        authenticator: &auth,
        ..finish
    };
    let (one, two) = tokio::join!(
        race.finish_maintenance(input.clone()),
        race.finish_maintenance(input.clone())
    );
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    counts(&a, &c, "passkey", 1, 0).await;
    assert!(finish.finish_maintenance(input).await.is_err());
    counts(&a, &c, "passkey", 1, 0).await;
    completed(&a, &c, Factor::Passkey).await;
    a.close().await;
    db.drop_database().await.unwrap();
}

#[tokio::test]
async fn approved_maintenance_totp_finish_is_atomic_and_single_use() {
    let (db, a, c) = granted("totp").await;
    counts(&a, &c, "totp", 0, 0).await;
    let begin = BeginTotpEnrollment {
        uow: &a.uow,
        admins: &a.admins,
        sessions: &a.sessions,
        audit: &a.audit,
        authenticator: &a.authenticator,
        clock: &a.clock,
        ids: &a.ids,
        policy: &a.policy,
    };
    let input = BeginTotpEnrollmentInput {
        proof: primary(&a, &c).await,
        predecessor: None,
    };
    assert!(begin.execute(input.clone()).await.is_err());
    let start = begin.begin_maintenance(input).await.unwrap();
    assert!(start.no_store);
    let now = u64::try_from(a.clock.now().await.unwrap().unix_timestamp()).unwrap();
    let device =
        totp_rs::Totp::from_url(std::str::from_utf8(start.provisioning.expose()).unwrap()).unwrap();
    let input = FinishTotpEnrollmentInput {
        proof: check(&a, start.token, start.binding, TokenPurpose::Ceremony).await,
        credential: start.credential,
        code: secret(&device.generate(now).to_string()),
    };
    let finish = FinishTotpEnrollment {
        uow: &a.uow,
        admins: &a.admins,
        sessions: &a.sessions,
        credentials: &a.credentials,
        audit: &a.audit,
        authenticator: &a.authenticator,
        clock: &a.clock,
        ids: &a.ids,
        policy: &a.policy,
    };
    assert!(finish.execute(input.clone()).await.is_err());
    a.database.install_audit_rejection().await.unwrap();
    assert_eq!(
        finish
            .finish_maintenance(input.clone())
            .await
            .unwrap_err()
            .code(),
        ErrorCode::PrerequisiteUnavailable
    );
    counts(&a, &c, "totp", 0, 1).await;
    a.database.remove_audit_rejection().await.unwrap();
    let barrier = Barrier::new(2);
    let auth = CoordinatedAuthenticator::totp_race(&a.authenticator, &barrier);
    let race = FinishTotpEnrollment {
        authenticator: &auth,
        ..finish
    };
    let (one, two) = tokio::join!(
        race.finish_maintenance(input.clone()),
        race.finish_maintenance(input.clone())
    );
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    counts(&a, &c, "totp", 1, 0).await;
    assert!(finish.finish_maintenance(input).await.is_err());
    counts(&a, &c, "totp", 1, 0).await;
    assert_eq!(
        a.database.last_totp_step(start.credential).await.unwrap(),
        Some(now / 30)
    );
    completed(&a, &c, Factor::Totp).await;
    a.close().await;
    db.drop_database().await.unwrap();
}
