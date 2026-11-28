use infra_postgres::audit_repository::PostgresAuditRepository;
use infra_postgres::unit_of_work::PostgresUnitOfWork;
use kernel::error::DomainError;
use kernel::ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::contracts::audit_repository::{
    AuditRepositoryContractHarness, audit_repository_contract,
};
use testkit::fixtures::database::FixtureDatabase;

struct Harness {
    database: FixtureDatabase,
    uow: PostgresUnitOfWork,
    foreign_uow: PostgresUnitOfWork,
    repository: PostgresAuditRepository,
}

#[async_trait::async_trait]
impl AuditRepositoryContractHarness for Harness {
    type Uow = PostgresUnitOfWork;
    type Repository = PostgresAuditRepository;

    fn uow(&self) -> &Self::Uow {
        &self.uow
    }

    fn repository(&self) -> &Self::Repository {
        &self.repository
    }

    async fn fail_next_append(&self) -> Result<(), DomainError> {
        // setval is nontransactional: arm exactly the next append without
        // depending on the number of events written by earlier contract cases.
        sqlx::query("SELECT setval('contract_audit_failure', 1, false)")
            .execute(self.database.admin_pool())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn write_companion(&self, tx: &mut TxHandle) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        sqlx::query(
            "INSERT INTO audit_log (
                 id, event_key, actor_type, actor_id, action, subject_type, subject_id,
                 occurred_at, reason_code, factor
             ) VALUES (
                 '019a53a0-0000-7000-8000-00000000aa01',
                 '019a53a0-0000-7000-8000-00000000aa02',
                 'admin', '019a53a0-0000-7000-8000-000000000001',
                 'signed_in', 'admin', '019a53a0-0000-7000-8000-000000000001',
                 '1970-01-01T00:00:00Z', 'authentication', 'passkey'
             )",
        )
        .execute(connection)
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn companion_exists(&self, tx: &mut TxHandle) -> Result<bool, DomainError> {
        let connection = self.uow.readable_connection(tx)?;
        sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM audit_log
                 WHERE id = '019a53a0-0000-7000-8000-00000000aa01'
             )",
        )
        .fetch_one(connection)
        .await
        .map_err(|_| unavailable())
    }

    async fn begin_foreign(&self) -> Result<TxHandle, DomainError> {
        self.foreign_uow.begin(TransactionMode::ReadWrite).await
    }

    async fn seed_historical_schedule(
        &self,
        event: admin::domain::audit::AuditEntry,
    ) -> Result<(), DomainError> {
        use admin::domain::audit::{Actor, AuditMetadata, Subject};
        let Actor::Admin(actor) = event.actor() else {
            panic!("historical schedules require admin actors")
        };
        let Subject::Change(change) = event.subject() else {
            panic!("change fixture")
        };
        let AuditMetadata::Schedule(metadata) = event.metadata() else {
            panic!("schedule fixture")
        };
        sqlx::query("INSERT INTO audit_log (id,event_key,actor_type,actor_id,action,subject_type,subject_id,occurred_at,reason_code,revision_id,approval_id,scheduled_at) VALUES ($1,$2,'admin',$3,'scheduled','change',$4,$5,'change_scheduled',$6,$7,$8)")
            .bind(event.id().as_uuid()).bind(event.event_key().as_uuid()).bind(actor.as_uuid()).bind(change.as_uuid()).bind(event.occurred_at())
            .bind(metadata.revision_id().as_uuid()).bind(metadata.approval_id().as_uuid()).bind(metadata.scheduled_at().utc())
            .execute(self.database.admin_pool()).await.map_err(|_| unavailable())?;
        Ok(())
    }
}

fn unavailable() -> DomainError {
    DomainError::unavailable(kernel::error::ErrorCode::PrerequisiteUnavailable)
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn scheduled_zone_round_trips_and_retries_exactly(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(options, connect).await.unwrap();
    database
        .verify_migrated_and_role_separation()
        .await
        .unwrap();
    let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
    let harness = Harness {
        repository: PostgresAuditRepository::new(uow.clone()),
        foreign_uow: PostgresUnitOfWork::new(database.connect_runtime_pool(1).await.unwrap()),
        uow,
        database,
    };
    testkit::contracts::audit_repository::scheduled_zone_contract(&harness).await;
    harness.uow.pool().close().await;
    harness.foreign_uow.pool().close().await;
    harness.database.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn historical_zone_preserves_pagination_and_rejects_unverified_retry(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(options, connect).await.unwrap();
    let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
    let harness = Harness {
        repository: PostgresAuditRepository::new(uow.clone()),
        foreign_uow: PostgresUnitOfWork::new(database.connect_runtime_pool(1).await.unwrap()),
        uow,
        database,
    };
    testkit::contracts::audit_repository::historical_zone_contract(&harness).await;
    harness.uow.pool().close().await;
    harness.foreign_uow.pool().close().await;
    harness.database.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_repository_contract_postgres(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .expect("connect migrated fixture database");
    database
        .verify_migrated_and_role_separation()
        .await
        .expect("fixture roles and migration ownership must be ready");
    let runtime = database
        .connect_runtime_pool(4)
        .await
        .expect("connect restricted runtime pool");
    let foreign = database
        .connect_runtime_pool(1)
        .await
        .expect("connect foreign restricted runtime pool");
    let uow = PostgresUnitOfWork::new(runtime);
    let repository = PostgresAuditRepository::new(uow.clone());
    sqlx::raw_sql(
        "CREATE SEQUENCE contract_audit_failure START 2;
         CREATE FUNCTION contract_fail_next_audit_append()
         RETURNS TRIGGER LANGUAGE plpgsql SECURITY DEFINER AS $$
         BEGIN
             IF nextval('contract_audit_failure') = 1 THEN
                 RAISE EXCEPTION 'contract-injected audit dependency failure';
             END IF;
             RETURN NEW;
         END;
         $$;
         CREATE TRIGGER contract_fail_next_audit_append
         BEFORE INSERT ON audit_log
         FOR EACH ROW EXECUTE FUNCTION contract_fail_next_audit_append();",
    )
    .execute(database.admin_pool())
    .await
    .expect("install one-shot audit failure fixture");
    let harness = Harness {
        database,
        foreign_uow: PostgresUnitOfWork::new(foreign),
        uow,
        repository,
    };

    audit_repository_contract(&harness).await;

    harness.uow.pool().close().await;
    harness.foreign_uow.pool().close().await;
    harness.database.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn historical_schedule_without_zone_remains_visible(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    use admin::ports::audit_repository::{AuditFilter, AuditQuery, AuditRepository};
    let database = FixtureDatabase::connect(options, connect).await.unwrap();
    let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(2).await.unwrap());
    sqlx::query("INSERT INTO audit_log (id,event_key,actor_type,actor_id,action,subject_type,subject_id,occurred_at,reason_code,revision_id,approval_id,scheduled_at) VALUES ('019a53a0-0000-7000-8000-000000000001','019a53a0-0000-7000-8000-000000000002','admin','019a53a0-0000-7000-8000-000000000003','scheduled','change','019a53a0-0000-7000-8000-000000000004','2026-01-01Z','change_scheduled','019a53a0-0000-7000-8000-000000000005','019a53a0-0000-7000-8000-000000000006','2026-01-02Z')")
        .execute(database.admin_pool()).await.unwrap();
    let mut tx = uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let page = PostgresAuditRepository::new(uow.clone())
        .search(
            &mut tx,
            AuditQuery::new(
                AuditFilter::new(None, None, None, None, None).unwrap(),
                None,
                1,
            )
            .unwrap(),
        )
        .await
        .expect("historical row must not disappear or fail the whole page");
    assert_eq!(page.entries.len(), 1);
    let admin::domain::audit::AuditMetadata::Schedule(evidence) = page.entries[0].metadata() else {
        panic!("schedule evidence missing")
    };
    assert_eq!(
        evidence.zone,
        admin::domain::audit::ZoneEvidence::Unavailable
    );
    uow.commit(tx).await.unwrap();
    uow.pool().close().await;
    database.close().await;
}
