//! T400: real publication/audit atomicity acceptance.

#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{publication::PublicationState, settings::SettingKey},
    ports::publication_repository::PublicationRepository as _,
};
use infra_postgres::publication_repository::PostgresPublicationRepository;
use kernel::{
    ids::VersionId,
    ports::unit_of_work::{TransactionMode, UnitOfWork as _},
};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn publication_and_audit_commit_together(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let request = fixture
        .seed_scheduled_publication(600, SettingKey::StudioTempUploadDays)
        .await;
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(50_000);
    let service = ScheduledPublish {
        uow: &fixture.uow,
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

    fixture.install_audit_rejection().await;
    assert!(service.execute(request.id()).await.is_err());

    let pool = fixture.database.connect_runtime_pool(1).await.unwrap();
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(610).as_uuid());
    let versions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM setting_versions WHERE setting_key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(versions, 1);
    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let stored = publications
        .get(&mut tx, request.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.state(), PublicationState::Pending);
    fixture.uow.rollback(tx).await.unwrap();

    fixture.remove_audit_rejection().await;
    let completed = service.execute(request.id()).await.unwrap();
    assert_eq!(completed.state(), PublicationState::Completed);
    let live_after: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        live_after,
        completed.completed_version_id().unwrap().as_uuid()
    );
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'published' AND subject_id = $1",
    )
    .bind(request.id().as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 1);
    let versions_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM setting_versions WHERE setting_key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(versions_after, 2);
}
