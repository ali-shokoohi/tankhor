//! T426: real draft revision and safe audit commit atomically.
#[path = "support/settings.rs"]
mod settings;

use admin::domain::{
    audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
    change_revision::ChangeValue,
};
use settings::{RealSettingsFixture, creator_admin, creator_session, now};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_draft_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealSettingsFixture::connect(database).await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    fixture.install_audit_rejection().await;
    assert!(
        fixture
            .save_draft(creator_session(), None, None, ChangeValue::Number(20))
            .await
            .is_err()
    );
    assert_eq!(fixture.change_draft_count().await, 0);
    assert_eq!(fixture.change_revision_count().await, 0);
    assert!(
        fixture
            .audit_entries(AuditAction::DraftSaved)
            .await
            .is_empty()
    );

    fixture.remove_audit_rejection().await;
    let draft = fixture
        .save_draft(creator_session(), None, None, ChangeValue::Number(20))
        .await
        .unwrap();
    let entries = fixture.audit_entries(AuditAction::DraftSaved).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(creator_admin()));
    assert_eq!(entry.subject(), Subject::Change(draft.id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::DraftChange);
    let AuditMetadata::Draft(metadata) = entry.metadata() else {
        panic!("wrong audit metadata")
    };
    assert_eq!(metadata.before(), None);
    assert_eq!(metadata.after(), ChangeValue::Number(20));
    assert_eq!(metadata.baseline_version(), draft.baseline_version());
    assert_eq!(metadata.revision_id(), draft.head().unwrap());
    assert!(metadata.scheduled_at().is_none());
    assert_eq!(fixture.change_draft_count().await, 1);
    assert_eq!(fixture.change_revision_count().await, 1);
    let safe = format!("{entry:?}");
    for canary in ["09120000001", "session", "phone", "secret", "payload"] {
        assert!(!safe.contains(canary));
    }
    fixture.close().await;
}
