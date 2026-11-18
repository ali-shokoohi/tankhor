//! T399: real lost-commit-acknowledgement acceptance.

#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        change_revision::{ChangeSubject, ChangeValue},
        publication::PublicationState,
        settings::{SettingKey, SettingValue},
    },
    ports::publication_repository::PublicationRepository as _,
};
use infra_postgres::{
    publication_repository::PostgresPublicationRepository, session_store::PostgresSessionStore,
    unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ApprovalId, ChangeId, PreviewId, RevisionId, VersionId},
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};

struct LostCommitAck {
    inner: PostgresUnitOfWork,
}

#[async_trait::async_trait]
impl UnitOfWork for LostCommitAck {
    async fn begin(&self, mode: TransactionMode) -> Result<TxHandle, DomainError> {
        self.inner.begin(mode).await
    }

    async fn commit(&self, tx: TxHandle) -> Result<(), DomainError> {
        // The real PostgreSQL commit succeeds; only its acknowledgement is lost.
        self.inner.commit(tx).await?;
        Err(DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown))
    }

    async fn rollback(&self, tx: TxHandle) -> Result<(), DomainError> {
        self.inner.rollback(tx).await
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn lost_commit_ack_resolves_by_publication_id(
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
            510,
        )
        .await;
    fixture
        .seed_approved_change(
            id::<ChangeId>(500),
            id::<RevisionId>(501),
            id::<ApprovalId>(502),
            id::<PreviewId>(503),
            ChangeSubject::Setting(SettingKey::AccountRecoveryDays),
            ChangeValue::Number(14),
            id::<VersionId>(510),
            None,
        )
        .await;

    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let sessions = PostgresSessionStore::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(40_000);
    let lost_ack = LostCommitAck {
        inner: fixture.uow.clone(),
    };
    let service = Publish {
        uow: &lost_ack,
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
    let input = PublishInput {
        actor,
        change: id::<ChangeId>(500).to_string(),
        approval: id::<ApprovalId>(502).to_string(),
        urgent: true,
    };

    let resolved = service.execute(input.clone()).await.unwrap();
    assert_eq!(resolved.state(), PublicationState::Completed);
    let repeated = service.execute(input).await.unwrap();
    assert_eq!(repeated.id(), resolved.id());
    assert_eq!(repeated.state(), PublicationState::Completed);

    let pool = fixture.database.connect_runtime_pool(1).await.unwrap();
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::AccountRecoveryDays.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, resolved.completed_version_id().unwrap().as_uuid());
    let effects: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'published' AND subject_id = $1",
    )
    .bind(resolved.id().as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(effects, 1);

    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let stored = publications
        .get(&mut tx, resolved.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.state(), PublicationState::Completed);
    fixture.uow.rollback(tx).await.unwrap();
}
