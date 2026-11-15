//! T422: real TOTP sign-in and safe factor audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, admin_id, credential_id, now};
use admin::{
    application::totp::FinishTotp,
    domain::audit::{Actor, AuditAction, AuditMetadata, Factor, ReasonCode, Subject},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_totp_signin_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let access = RealAccess::connect(database).await;
    let (input, step) = access.prepare_totp_login().await;
    let service = FinishTotp {
        uow: &access.uow,
        admins: &access.admins,
        credentials: &access.credentials,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    };
    access.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(access.session_count().await, 0);
    assert_eq!(access.audit_count().await, 0);
    assert_eq!(access.last_totp_step(credential_id()).await, None);
    assert_eq!(access.live_pending_count().await, 1);

    access.remove_audit_rejection().await;
    service.execute(input).await.unwrap();
    assert_eq!(access.session_count().await, 1);
    assert_eq!(access.last_totp_step(credential_id()).await, Some(step));
    let entries = access.audit_entries(AuditAction::SignedIn).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(admin_id()));
    assert_eq!(entry.subject(), Subject::Admin(admin_id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::Authentication);
    assert_eq!(entry.metadata(), &AuditMetadata::Factor(Factor::Totp));
    let safe = format!("{entry:?}");
    for canary in ["654321", "totp-secret", "otpauth://", "session", "envelope"] {
        assert!(!safe.contains(canary));
    }
    access.close().await;
}
