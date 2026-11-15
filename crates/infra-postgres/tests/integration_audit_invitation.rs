//! T424: real another-admin invitation and safe audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, actor_id, now, secret};
use admin::{
    application::invite_admin::{InviteAdmin, InviteAdminInput},
    domain::{
        admin_state::Eligibility,
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
    },
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_invitation_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let access = RealAccess::connect(database).await;
    let actor = access.prepare_recovery_actor().await;
    let service = InviteAdmin {
        uow: &access.uow,
        admins: &access.admins,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    };
    let input = InviteAdminInput {
        actor,
        phone: secret("+989120000002"),
        reason: Some(ReasonCode::AdminAddition),
    };
    access.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(access.audit_count().await, 0);
    assert_eq!(access.session_count().await, 1);

    access.remove_audit_rejection().await;
    let target = service.execute(input).await.unwrap();
    let entries = access.audit_entries(AuditAction::Invited).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(actor_id()));
    assert_eq!(entry.subject(), Subject::Admin(target));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::AdminAddition);
    assert_eq!(
        entry.metadata(),
        &AuditMetadata::Invitation {
            before: None,
            after: Eligibility::Invited,
        }
    );
    assert_eq!(access.active_credential_count(target).await, 0);
    assert_eq!(access.session_count().await, 1);
    let safe = format!("{entry:?}");
    for canary in ["09120000002", "+989120000002", "phone", "identity"] {
        assert!(!safe.contains(canary));
    }
    access.close().await;
}
