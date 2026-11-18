//! T395/T396: real scheduled-authority integration evidence.

#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{
        change_revision::{ChangeSubject, ChangeValue},
        publication::{PublicationCancellationReason, PublicationRequest, PublicationState},
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        admin_repository::AdminRepository, change_repository::ChangeRepository,
        publication_repository::PublicationRepository,
    },
};
use infra_postgres::publication_repository::PostgresPublicationRepository;
use kernel::{
    ids::{ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    ports::unit_of_work::{TransactionMode, UnitOfWork as _},
};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};
use time::Duration;

async fn seed_schedule(
    fixture: &RealPublicationFixture,
    sequence: u16,
    key: SettingKey,
) -> PublicationRequest {
    let baseline = id::<VersionId>(sequence + 10);
    let (baseline_value, changed_value) = match key {
        SettingKey::BuyerMaxPermanentPhotos => (5, 8),
        _ => (30, 14),
    };
    fixture
        .seed_setting(key, SettingValue::Number(baseline_value), sequence + 10)
        .await;
    let scheduled_at = now() - Duration::hours(1);
    fixture
        .seed_approved_change(
            id::<ChangeId>(sequence),
            id::<RevisionId>(sequence + 1),
            id::<ApprovalId>(sequence + 2),
            id::<PreviewId>(sequence + 3),
            ChangeSubject::Setting(key),
            ChangeValue::Number(changed_value),
            baseline,
            Some(scheduled_at),
        )
        .await;
    let mut tx = fixture.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let draft = fixture
        .changes
        .draft(&mut tx, id::<ChangeId>(sequence))
        .await
        .unwrap()
        .unwrap();
    let preview = fixture
        .changes
        .latest_preview(
            &mut tx,
            id::<ChangeId>(sequence),
            id::<RevisionId>(sequence + 1),
        )
        .await
        .unwrap()
        .unwrap();
    let approval = fixture
        .changes
        .approval(&mut tx, id::<ApprovalId>(sequence + 2))
        .await
        .unwrap()
        .unwrap();
    let scheduler = fixture
        .admins
        .get(&mut tx, scheduler_admin())
        .await
        .unwrap()
        .unwrap();
    let schedule = ScheduledTime::authorized_execution(scheduled_at, "UTC".to_owned());
    let request = PublicationRequest::new_scheduled(
        id::<PublicationId>(sequence + 4),
        &scheduler,
        &draft,
        &approval,
        &preview,
        baseline,
        &schedule,
        None,
    )
    .unwrap();
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    publications
        .request_or_retry(&mut tx, request.clone())
        .await
        .unwrap();
    fixture.uow.commit(tx).await.unwrap();
    request
}

fn service<'a>(
    fixture: &'a RealPublicationFixture,
    publications: &'a PostgresPublicationRepository,
    clock: &'a FixedClock,
    ids: &'a SequenceIdGenerator,
) -> ScheduledPublish<'a> {
    ScheduledPublish {
        uow: &fixture.uow,
        admins: &fixture.admins,
        settings: &fixture.settings,
        flags: &fixture.flags,
        changes: &fixture.changes,
        publications,
        audit: &fixture.audits,
        clock,
        ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn scheduled_publish_real_security_epoch_control_and_cancellation(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(10_000);
    let service = service(&fixture, &publications, &clock, &ids);

    let control = seed_schedule(&fixture, 100, SettingKey::BuyerTempPhotoDays).await;
    let completed = service.execute(control.id()).await.unwrap();
    assert_eq!(completed.state(), PublicationState::Completed);
    assert_eq!(completed.completed_at(), Some(now()));

    let restored = seed_schedule(&fixture, 200, SettingKey::BuyerMaxPermanentPhotos).await;
    fixture.deactivate_admin(scheduler_admin()).await;
    fixture.reactivate_admin(scheduler_admin()).await;

    // A fresh runtime connection and service execution must still cancel the old epoch.
    let fresh_pool = fixture.database.connect_runtime_pool(1).await.unwrap();
    let fresh_uow = infra_postgres::unit_of_work::PostgresUnitOfWork::new(fresh_pool.clone());
    let fresh_publications = PostgresPublicationRepository::new(fresh_uow.clone());
    let fresh_admins =
        infra_postgres::admin_repository::PostgresAdminRepository::new(fresh_uow.clone());
    let fresh_settings =
        infra_postgres::settings_repository::PostgresSettingsRepository::new(fresh_uow.clone());
    let fresh_flags =
        infra_postgres::flag_repository::PostgresFlagRepository::new(fresh_uow.clone());
    let fresh_changes =
        infra_postgres::change_repository::PostgresChangeRepository::new(fresh_uow.clone());
    let fresh_audits =
        infra_postgres::audit_repository::PostgresAuditRepository::new(fresh_uow.clone());
    let fresh_service = ScheduledPublish {
        uow: &fresh_uow,
        admins: &fresh_admins,
        settings: &fresh_settings,
        flags: &fresh_flags,
        changes: &fresh_changes,
        publications: &fresh_publications,
        audit: &fresh_audits,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let cancelled = fresh_service.execute(restored.id()).await.unwrap();
    assert_eq!(cancelled.state(), PublicationState::Cancelled);
    assert_eq!(
        cancelled.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged)
    );
    assert_eq!(cancelled.cancelled_at(), Some(now()));

    let repeated = fresh_service.execute(restored.id()).await;
    assert!(
        repeated.is_err(),
        "terminal cancellation cannot execute again"
    );

    let row: (uuid::Uuid, uuid::Uuid, String, i64) = sqlx::query_as(
        "SELECT actor_id, approver_id, executed_by, COUNT(*) OVER ()
         FROM audit_log WHERE action = 'scheduled_cancelled' AND subject_id = $1",
    )
    .bind(restored.id().as_uuid())
    .fetch_one(&fresh_pool)
    .await
    .unwrap();
    assert_eq!(row.0, scheduler_admin().as_uuid());
    assert_eq!(row.1, approver_admin().as_uuid());
    assert_eq!(row.2, "system_worker");
    assert_eq!(row.3, 1);

    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::BuyerMaxPermanentPhotos.as_str())
            .fetch_one(&fresh_pool)
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(210).as_uuid());
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn scheduled_cancellation_real_audit_failure_rolls_back(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(20_000);
    let service = service(&fixture, &publications, &clock, &ids);
    let request = seed_schedule(&fixture, 300, SettingKey::StudioTempUploadDays).await;
    fixture.revoke_admin(scheduler_admin()).await;
    fixture.install_audit_rejection().await;

    assert!(service.execute(request.id()).await.is_err());
    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let pending = publications
        .get(&mut tx, request.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pending.state(), PublicationState::Pending);
    fixture.uow.rollback(tx).await.unwrap();

    fixture.remove_audit_rejection().await;
    let cancelled = service.execute(request.id()).await.unwrap();
    assert_eq!(cancelled.state(), PublicationState::Cancelled);
    assert_eq!(
        cancelled.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminRevoked)
    );
}
