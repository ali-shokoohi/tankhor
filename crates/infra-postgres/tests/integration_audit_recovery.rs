//! T425: real another-admin recovery and target-safe audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, active_admin, actor_id, admin_id, now};
use admin::{
    application::recover_admin::{RecoverAdmin, RecoverAdminInput},
    domain::audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_recovery_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let access = RealAccess::connect(database).await;
    let actor = access.prepare_recovery_actor().await;
    access.seed_admin(&active_admin()).await;
    let service = RecoverAdmin {
        uow: &access.uow,
        admins: &access.admins,
        sessions: &access.sessions,
        credentials: &access.credentials,
        otp: &access.otps,
        audit: &access.audit,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    };
    let input = RecoverAdminInput {
        actor,
        target: admin_id(),
        reason: Some(ReasonCode::AdminRecovery),
    };
    access.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(access.admin_epoch(admin_id()).await, 0);
    assert_eq!(access.audit_count().await, 0);

    access.remove_audit_rejection().await;
    service.execute(input).await.unwrap();
    assert_eq!(access.admin_epoch(admin_id()).await, 1);
    let entries = access.audit_entries(AuditAction::Recovered).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(actor_id()));
    assert_eq!(entry.subject(), Subject::Admin(admin_id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::AdminRecovery);
    assert_eq!(
        entry.metadata(),
        &AuditMetadata::Eligibility {
            before: true,
            after: false,
        }
    );
    let safe = format!("{entry:?}");
    for canary in ["09120000001", "+989120000001", "phone", "session"] {
        assert!(!safe.contains(canary));
    }
    access.close().await;
}
