//! T401: real published recovery-window policy acceptance.

#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        change_revision::{ChangeSubject, ChangeValue},
        impact_recovery::{ExistingRecovery, PendingRecoverySnapshot, assess_recovery_window},
        publication::PublicationState,
        settings::{SettingKey, SettingValue},
    },
};
use infra_postgres::{
    publication_repository::PostgresPublicationRepository, session_store::PostgresSessionStore,
};
use kernel::ids::{ApprovalId, ChangeId, PreviewId, RevisionId, VersionId};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};
use time::macros::datetime;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn published_recovery_policy_is_new_requests_only_postgres(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let actor = fixture.seed_scheduler_session().await;
    fixture
        .seed_setting(
            SettingKey::AccountRecoveryDays,
            SettingValue::Number(30),
            710,
        )
        .await;
    fixture
        .seed_approved_change(
            id::<ChangeId>(700),
            id::<RevisionId>(701),
            id::<ApprovalId>(702),
            id::<PreviewId>(703),
            ChangeSubject::Setting(SettingKey::AccountRecoveryDays),
            ChangeValue::Number(14),
            id::<VersionId>(710),
            None,
        )
        .await;

    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let sessions = PostgresSessionStore::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(60_000);
    let service = Publish {
        uow: &fixture.uow,
        sessions: &sessions,
        admins: &fixture.admins,
        settings: &fixture.settings,
        flags: &fixture.flags,
        changes: &fixture.changes,
        publications: &publications,
        audit: &fixture.audits,
        clock: &clock,
        ids: &ids,
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let published = service
        .execute(PublishInput {
            actor,
            change: id::<ChangeId>(700).to_string(),
            approval: id::<ApprovalId>(702).to_string(),
            urgent: true,
        })
        .await
        .unwrap();
    assert_eq!(published.state(), PublicationState::Completed);

    let pool = fixture.database.connect_runtime_pool(1).await.unwrap();
    let (live_version, live_days): (uuid::Uuid, i64) = sqlx::query_as(
        "SELECT v.id, v.numeric_value FROM settings s
         JOIN setting_versions v ON v.id = s.current_version_id WHERE s.key = $1",
    )
    .bind(SettingKey::AccountRecoveryDays.as_str())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        live_version,
        published.completed_version_id().unwrap().as_uuid()
    );
    assert_eq!(live_days, 14);
    let history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM setting_versions WHERE setting_key = 'account_recovery_days'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(history, 2);

    let pending_d = datetime!(2026-01-31 00:00 UTC);
    let impact = assess_recovery_window(
        u32::try_from(live_days).unwrap(),
        PendingRecoverySnapshot::new(pending_d),
        now(),
        now(),
    )
    .unwrap();
    assert_eq!(
        impact.existing_recovery(),
        ExistingRecovery::EndDatePreserved
    );
    assert_eq!(impact.pending_end_date(), pending_d);
    assert_eq!(
        impact.new_request_end_date(),
        datetime!(2026-01-15 00:00 UTC)
    );
}
