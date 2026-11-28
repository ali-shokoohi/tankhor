//! T419: real primary challenge issuance and its audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, SmsFixture, active_admin, admin_id, now, secret};
use admin::{
    application::request_admin_otp::{RequestAdminOtp, RequestOtp},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        auth_state::{AuthPurpose, BindingDigest},
    },
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_otp_request_matches_committed_action(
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
    access.install_audit_rejection().await;
    let service = RequestAdminOtp {
        uow: &access.uow,
        admins: &access.admins,
        rates: &access.rates,
        otps: &access.otps,
        audits: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        primary: &sms.primary,
        secondary: &sms.secondary,
        policy: &access.policy,
    };
    service
        .execute(RequestOtp {
            phone: secret("09120000001"),
            browser: BindingDigest::new([7; 32]),
            origin: BindingDigest::new([8; 32]),
            purpose: AuthPurpose::SignIn,
            predecessor: None,
        })
        .await
        .unwrap();
    assert!(service.process_one().await.is_err());
    assert_eq!(access.otp_count().await, 0);
    assert_eq!(access.audit_count().await, 0);
    assert!(sms.server.received_requests().await.unwrap().is_empty());

    access.remove_audit_rejection().await;
    assert!(service.process_one().await.unwrap());
    assert_eq!(sms.server.received_requests().await.unwrap().len(), 1);
    assert_eq!(access.otp_count().await, 1);
    let entries = access.audit_entries(AuditAction::OtpRequested).await;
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
    assert_eq!(access.session_count().await, 0);
    access.close().await;
}
