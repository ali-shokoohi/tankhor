//! T420: real restricted primary proof and its audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, SmsFixture, active_admin, admin_id, now, secret};
use admin::{
    application::verify_admin_otp::{VerifyAdminOtp, VerifyOtp},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        auth_state::{AuthPurpose, BindingDigest},
    },
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_otp_verify_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .expect("connect migrated fixture database");
    let access = RealAccess::connect(database).await;
    let sms = SmsFixture::start().await;
    let admin = active_admin();
    access.seed_admin(&admin).await;
    let (challenge, code) = access.request_otp(&sms, &admin).await;
    let input = VerifyOtp {
        phone: secret("+989120000001"),
        challenge,
        code,
        browser: BindingDigest::new([7; 32]),
        origin: BindingDigest::new([8; 32]),
        purpose: AuthPurpose::SignIn,
    };
    let service = VerifyAdminOtp {
        uow: &access.uow,
        admins: &access.admins,
        rates: &access.rates,
        otps: &access.otps,
        sessions: &access.sessions,
        audits: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    };
    access.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(access.live_pending_count().await, 0);
    assert_eq!(access.audit_count().await, 1);
    assert!(
        access
            .audit_entries(AuditAction::PrimaryVerified)
            .await
            .is_empty()
    );

    access.remove_audit_rejection().await;
    let proof = service.execute(input.clone()).await.unwrap();
    assert_eq!(proof.binding.target, admin_id());
    assert_eq!(access.live_pending_count().await, 1);
    assert_eq!(access.audit_count().await, 2);
    let entries = access.audit_entries(AuditAction::PrimaryVerified).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(admin_id()));
    assert_eq!(entry.subject(), Subject::Admin(admin_id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::Authentication);
    assert_eq!(entry.metadata(), &AuditMetadata::None);
    let safe = format!("{entry:?}");
    for canary in ["09120000001", "+989120000001", "123456", "987001"] {
        assert!(!safe.contains(canary));
    }
    assert!(service.execute(input).await.is_err());
    assert_eq!(
        access
            .audit_entries(AuditAction::PrimaryVerified)
            .await
            .len(),
        1
    );
    access.close().await;
}
