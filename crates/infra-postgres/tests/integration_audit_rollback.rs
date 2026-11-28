//! T431: real rollback draft, retained history, and safe audit commit atomically.
#[path = "support/settings.rs"]
mod settings;

use admin::{
    application::rollback::{Rollback, RollbackInput},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        change_revision::ChangeValue,
        settings::{SettingKey, SettingValue},
    },
};
use kernel::ids::VersionId;
use settings::{RealSettingsFixture, creator_admin, creator_session, id, now};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn rollback_can_create_a_second_reviewed_change_for_the_same_setting(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let fixture =
        RealSettingsFixture::connect(FixtureDatabase::connect(pool, options).await.unwrap()).await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    let baseline: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key='upload_max_mb'")
            .fetch_one(fixture.services.uow.pool())
            .await
            .unwrap();
    // Keep the original draft/revision in storage when the live pointer advances,
    // unlike the direct live-version-only fixture in the audit atomicity test.
    let original = fixture
        .save_draft(creator_session(), None, None, ChangeValue::Number(16))
        .await
        .unwrap();
    fixture
        .publish_setting_value(SettingKey::UploadMaxMb, SettingValue::Number(16), 200)
        .await;
    let s = &fixture.services;
    let result = Rollback {
        uow: &s.uow,
        sessions: &s.sessions,
        admins: &s.admins,
        settings: &s.settings,
        flags: &s.flags,
        changes: &s.changes,
        audit: &s.audit,
        clock: &s.clock,
        ids: &s.ids,
    }
    .execute(RollbackInput {
        operation: "019a53a0-0000-7000-8000-000000000046".parse().unwrap(),
        actor: creator_session(),
        subject: "setting:upload_max_mb".into(),
        historical_version: baseline.to_string(),
    })
    .await;
    let rollback =
        result.expect("rollback must create a distinct draft while retaining the original change");
    assert_ne!(original.id(), rollback.id());
    assert_eq!(rollback.current().unwrap().value(), ChangeValue::Number(15));
    assert_eq!(fixture.change_draft_count().await, 2);
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_rollback_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealSettingsFixture::connect(database).await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    let historical_uuid: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::UploadMaxMb.as_str())
            .fetch_one(fixture.services.uow.pool())
            .await
            .unwrap();
    let historical: VersionId = historical_uuid.to_string().parse().unwrap();
    fixture
        .publish_setting_value(SettingKey::UploadMaxMb, SettingValue::Number(20), 200)
        .await;
    let service = Rollback {
        uow: &fixture.services.uow,
        sessions: &fixture.services.sessions,
        admins: &fixture.services.admins,
        settings: &fixture.services.settings,
        flags: &fixture.services.flags,
        changes: &fixture.services.changes,
        audit: &fixture.services.audit,
        clock: &fixture.services.clock,
        ids: &fixture.services.ids,
    };
    let input = RollbackInput {
        operation: "019a53a0-0000-7000-8000-000000000046".parse().unwrap(),
        actor: creator_session(),
        subject: format!("setting:{}", SettingKey::UploadMaxMb.as_str()),
        historical_version: historical.to_string(),
    };
    fixture.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(fixture.change_draft_count().await, 0);
    assert_eq!(fixture.change_revision_count().await, 0);
    assert!(
        fixture
            .audit_entries(AuditAction::RollbackCreated)
            .await
            .is_empty()
    );

    fixture.remove_audit_rejection().await;
    let draft = service.execute(input).await.unwrap();
    assert_eq!(draft.current().unwrap().value(), ChangeValue::Number(15));
    assert_eq!(draft.current().unwrap().created_by(), creator_admin());
    assert_eq!(draft.baseline_version(), id::<VersionId>(200));
    let entries = fixture.audit_entries(AuditAction::RollbackCreated).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(creator_admin()));
    assert_eq!(entry.subject(), Subject::Change(draft.id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::RollbackCreated);
    let AuditMetadata::Rollback(metadata) = entry.metadata() else {
        panic!("wrong audit metadata")
    };
    assert_eq!(metadata.historical_version_id(), historical);
    assert_eq!(metadata.new_revision_id(), draft.head().unwrap());
    assert_eq!(metadata.baseline_version(), id::<VersionId>(200));
    assert_eq!(fixture.change_draft_count().await, 1);
    assert_eq!(fixture.change_revision_count().await, 1);
    let versions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM setting_versions WHERE setting_key = $1")
            .bind(SettingKey::UploadMaxMb.as_str())
            .fetch_one(fixture.services.uow.pool())
            .await
            .unwrap();
    assert_eq!(versions, 2);
    let historical_value: i64 =
        sqlx::query_scalar("SELECT numeric_value FROM setting_versions WHERE id = $1")
            .bind(historical_uuid)
            .fetch_one(fixture.services.uow.pool())
            .await
            .unwrap();
    assert_eq!(historical_value, 15);
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::UploadMaxMb.as_str())
            .fetch_one(fixture.services.uow.pool())
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(200).as_uuid());
    let safe = format!("{entry:?}");
    for canary in ["payload", "session", "secret", "phone", "assertion"] {
        assert!(!safe.contains(canary));
    }
    fixture.close().await;
}
