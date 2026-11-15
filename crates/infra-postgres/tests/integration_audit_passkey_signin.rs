//! T421: real passkey sign-in and safe factor audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, admin_id, credential_id, now};
use admin::{
    application::passkey::FinishPasskey,
    domain::audit::{Actor, AuditAction, AuditMetadata, Factor, ReasonCode, Subject},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_passkey_signin_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let access = RealAccess::connect(database).await;
    let input = access.prepare_passkey_login().await;
    let service = FinishPasskey {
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
    assert_eq!(access.credential_revision(credential_id()).await, 1);
    assert_eq!(access.live_pending_count().await, 1);

    access.remove_audit_rejection().await;
    service.execute(input).await.unwrap();
    assert_eq!(access.session_count().await, 1);
    assert_eq!(access.credential_revision(credential_id()).await, 2);
    let entries = access.audit_entries(AuditAction::SignedIn).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(admin_id()));
    assert_eq!(entry.subject(), Subject::Admin(admin_id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::Authentication);
    assert_eq!(entry.metadata(), &AuditMetadata::Factor(Factor::Passkey));
    let safe = format!("{entry:?}");
    for canary in [
        "credential",
        "assertion",
        "session",
        "secret",
        "09120000001",
    ] {
        assert!(!safe.contains(canary));
    }
    access.close().await;
}
