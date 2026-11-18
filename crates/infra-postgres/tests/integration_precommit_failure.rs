//! T398: real precommit-crash acceptance.

#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{publication::PublicationState, settings::SettingKey},
    ports::publication_repository::PublicationRepository as _,
};
use infra_postgres::{
    publication_repository::PostgresPublicationRepository, unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::VersionId,
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};

struct CrashBeforeCommit {
    inner: PostgresUnitOfWork,
}

#[async_trait::async_trait]
impl UnitOfWork for CrashBeforeCommit {
    async fn begin(&self, mode: TransactionMode) -> Result<TxHandle, DomainError> {
        self.inner.begin(mode).await
    }

    async fn commit(&self, tx: TxHandle) -> Result<(), DomainError> {
        // Test-owned crash boundary: abort immediately before COMMIT reaches PostgreSQL.
        self.inner.rollback(tx).await?;
        Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))
    }

    async fn rollback(&self, tx: TxHandle) -> Result<(), DomainError> {
        self.inner.rollback(tx).await
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn crash_before_commit_leaves_no_live_change(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let request = fixture
        .seed_scheduled_publication(400, SettingKey::BuyerTempPhotoDays)
        .await;
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(30_000);
    let crashing_uow = CrashBeforeCommit {
        inner: fixture.uow.clone(),
    };
    let service = ScheduledPublish {
        uow: &crashing_uow,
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

    assert!(service.execute(request.id()).await.is_err());

    let pool = fixture.database.connect_runtime_pool(1).await.unwrap();
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::BuyerTempPhotoDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(410).as_uuid());
    let versions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM setting_versions WHERE setting_key = $1")
            .bind(SettingKey::BuyerTempPhotoDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(versions, 1);
    let success_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'published' AND subject_id = $1",
    )
    .bind(request.id().as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(success_audits, 0);

    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let stored = publications
        .get(&mut tx, request.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.state(), PublicationState::Pending);
    fixture.uow.rollback(tx).await.unwrap();
}
