use infra_postgres::admin_repository::PostgresAdminRepository;
use infra_postgres::audit_repository::PostgresAuditRepository;
use infra_postgres::unit_of_work::PostgresUnitOfWork;
use kernel::error::DomainError;
use kernel::ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::contracts::admin_repository::{
    AdminRepositoryContractHarness, admin_repository_contract,
};
use testkit::fixtures::database::FixtureDatabase;

struct Harness {
    database: FixtureDatabase,
    uow: PostgresUnitOfWork,
    foreign_uow: PostgresUnitOfWork,
    repository: PostgresAdminRepository,
    audit: PostgresAuditRepository,
}

// Insert an ordinary, committed application disposition via the restricted role.
async fn issued(h: &PostgresUnitOfWork) -> admin::ports::admin_repository::RestoreClaim {
    use admin::{
        domain::{
            admin_state::{AdminState, Eligibility, SecurityEpoch},
            audit::{
                Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject,
            },
        },
        ports::{
            admin_repository::{AdminRepository, IdentityDigest, RestoreClaim},
            audit_repository::AuditRepository,
        },
    };
    let target = "019a53a0-0000-7000-8000-000000000091".parse().unwrap();
    let event = "019a53a0-0000-7000-8000-000000000092".parse().unwrap();
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let c = RestoreClaim {
        approval: [1; 16],
        generation: [2; 16],
        database: [3; 16],
        consumption: [4; 16],
        target,
        identity: [5; 32],
        digest: [6; 32],
        coordinator: "019a53a0-0000-7000-8000-000000000093".parse().unwrap(),
        issued_at: now,
        expires_at: now + time::Duration::MINUTE,
    };
    let r = PostgresAdminRepository::new(h.clone());
    let mut tx = h.begin(TransactionMode::ReadWrite).await.unwrap();
    r.invite(
        &mut tx,
        AdminState::new(target, Eligibility::Deactivated, SecurityEpoch::new(7)),
        IdentityDigest::new([8; 32]),
    )
    .await
    .unwrap();
    assert!(r.reserve_restore(&mut tx, &c, event).await.unwrap());
    PostgresAuditRepository::new(h.clone())
        .append(
            &mut tx,
            AuditEntry::try_from(AuditInput {
                id: event,
                event_key: event,
                actor: Some(Actor::RecoveryCoordinator(c.coordinator)),
                action: Some(AuditAction::RestoreEnrollmentGranted),
                subject: Some(Subject::Admin(target)),
                occurred_at: Some(now),
                reason: Some(ReasonCode::AdminRecovery),
                metadata: AuditMetadata::None,
            })
            .unwrap(),
        )
        .await
        .unwrap();
    h.commit(tx).await.unwrap();
    c
}

#[sqlx::test(migrations = false)]
async fn legacy_grant_is_identifiable_but_cannot_be_spent(
    pool: PgPoolOptions,
    opts: PgConnectOptions,
) {
    use admin::ports::admin_repository::AdminRepository;
    let db = FixtureDatabase::connect(pool, opts).await.unwrap();
    infra_postgres::MIGRATOR
        .run_to(12, db.admin_pool())
        .await
        .unwrap();
    let h = PostgresUnitOfWork::new(db.connect_runtime_pool(4).await.unwrap());
    let c = issued(&h).await;
    infra_postgres::MIGRATOR.run(db.admin_pool()).await.unwrap();
    let epoch: Option<String> = sqlx::query_scalar(
        "SELECT issuance_epoch::text FROM restore_enrollment_grants WHERE approval_id=$1",
    )
    .bind(uuid::Uuid::from_bytes(c.approval))
    .fetch_one(h.pool())
    .await
    .unwrap();
    assert!(epoch.is_none());
    let r = PostgresAdminRepository::new(h.clone());
    let mut tx = h.begin(TransactionMode::ReadWrite).await.unwrap();
    assert!(r.matches_restore(&mut tx, &c).await.unwrap());
    assert!(
        r.live_restore_grant(&mut tx, c.approval, c.target, c.issued_at)
            .await
            .is_err()
    );
    assert!(
        r.consume_restore_grant(&mut tx, c.approval, c.target, c.issued_at)
            .await
            .is_err()
    );
    h.rollback(tx).await.unwrap();
    h.close().await;
    db.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn rolled_back_spend_is_recoverable_and_racing_commits_are_exclusive(
    pool: PgPoolOptions,
    opts: PgConnectOptions,
) {
    use admin::ports::admin_repository::AdminRepository;
    let db = FixtureDatabase::connect(pool, opts).await.unwrap();
    let h = PostgresUnitOfWork::new(db.connect_runtime_pool(4).await.unwrap());
    let c = issued(&h).await;
    let r = PostgresAdminRepository::new(h.clone());
    let mut tx = h.begin(TransactionMode::ReadWrite).await.unwrap();
    r.consume_restore_grant(&mut tx, c.approval, c.target, c.issued_at)
        .await
        .unwrap();
    h.rollback(tx).await.unwrap();
    let barrier = tokio::sync::Barrier::new(2);
    let attempt = || async {
        let mut tx = h.begin(TransactionMode::ReadWrite).await.unwrap();
        barrier.wait().await;
        let ok = r
            .consume_restore_grant(&mut tx, c.approval, c.target, c.issued_at)
            .await
            .is_ok();
        h.commit(tx).await.unwrap();
        ok
    };
    let (a, b) = tokio::join!(attempt(), attempt());
    assert_ne!(a, b);
    let mut tx = h.begin(TransactionMode::ReadWrite).await.unwrap();
    assert!(r.matches_restore(&mut tx, &c).await.unwrap());
    assert!(
        r.live_restore_grant(&mut tx, c.approval, c.target, c.issued_at)
            .await
            .is_err()
    );
    h.rollback(tx).await.unwrap();
    h.close().await;
    db.close().await;
}

#[async_trait::async_trait]
impl AdminRepositoryContractHarness for Harness {
    type Uow = PostgresUnitOfWork;
    type Repository = PostgresAdminRepository;
    type Audit = PostgresAuditRepository;

    fn uow(&self) -> &Self::Uow {
        &self.uow
    }

    fn repository(&self) -> &Self::Repository {
        &self.repository
    }

    fn audit(&self) -> &Self::Audit {
        &self.audit
    }

    async fn fail_next_audit(&self) -> Result<(), DomainError> {
        // The nontransactional sequence is armed before the caller transaction starts.
        Ok(())
    }

    async fn begin_foreign(&self) -> Result<TxHandle, DomainError> {
        self.foreign_uow.begin(TransactionMode::ReadWrite).await
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn admin_repository_contract_postgres(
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
        .connect_runtime_pool(8)
        .await
        .expect("connect restricted runtime pool");
    let foreign = database
        .connect_runtime_pool(1)
        .await
        .expect("connect foreign restricted runtime pool");
    let uow = PostgresUnitOfWork::new(runtime);
    let repository = PostgresAdminRepository::new(uow.clone());
    let audit = PostgresAuditRepository::new(uow.clone());
    sqlx::raw_sql(
        "CREATE SEQUENCE contract_admin_audit_failure MINVALUE 0 START 0;
         CREATE FUNCTION contract_fail_admin_audit_append()
         RETURNS TRIGGER LANGUAGE plpgsql SECURITY DEFINER AS $$
         BEGIN
             IF nextval('contract_admin_audit_failure') = 0 THEN
                 RAISE EXCEPTION 'contract-injected audit dependency failure';
             END IF;
             RETURN NEW;
         END;
         $$;
         CREATE TRIGGER contract_fail_admin_audit_append
         BEFORE INSERT ON audit_log
         FOR EACH ROW EXECUTE FUNCTION contract_fail_admin_audit_append();",
    )
    .execute(database.admin_pool())
    .await
    .expect("install one-shot audit failure fixture");
    let harness = Harness {
        database,
        foreign_uow: PostgresUnitOfWork::new(foreign),
        uow,
        repository,
        audit,
    };

    admin_repository_contract(&harness).await;

    harness.uow.pool().close().await;
    harness.foreign_uow.pool().close().await;
    harness.database.close().await;
}
