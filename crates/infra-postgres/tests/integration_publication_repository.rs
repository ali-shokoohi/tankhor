//! T396: Run unchanged T370 shared generic contract against real PostgreSQL.
//! Prove independent-connection concurrency, cancellation, rescheduling, retries,
//! and recovery using the real adapter.

use admin::{
    domain::{
        admin_state::SecurityEpoch,
        change_revision::ChangeSubject,
        publication::{PublicationRequest, PublicationState},
        settings::SettingKey,
    },
    ports::{
        publication_repository::{ExpectedPublicationState, PublicationRepository},
        settings_repository::SettingsRepository,
    },
};
use infra_postgres::{
    audit_repository::PostgresAuditRepository, change_repository::PostgresChangeRepository,
    flag_repository::PostgresFlagRepository, publication_repository::PostgresPublicationRepository,
    settings_repository::PostgresSettingsRepository, unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    error::DomainError,
    ids::{AdminId, VersionId},
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    contracts::publication_repository::{
        PublicationRepositoryContractHarness,
        aba_live_version_invalidates_approval as contract_aba_live_version_invalidates_approval,
        overdue_effect_is_not_backdated as contract_overdue_effect_is_not_backdated,
        publication_repository_contract, publication_repository_contract_admins,
        stale_publication_state_rejects_stale_worker as contract_stale_publication_state_rejects_stale_worker,
        unknown_prerequisite_persists_blocked_reason as contract_unknown_prerequisite_persists_blocked_reason,
        unrelated_subject_change_preserves_approval as contract_unrelated_subject_change_preserves_approval,
        worker_and_http_publish_commit_one_effect as contract_worker_and_http_publish_commit_one_effect,
    },
    fixtures::database::FixtureDatabase,
};

struct Harness {
    uow: PostgresUnitOfWork,
    foreign_uow: PostgresUnitOfWork,
    repository: PostgresPublicationRepository,
    changes: PostgresChangeRepository,
    settings: PostgresSettingsRepository,
    flags: PostgresFlagRepository,
    audits: PostgresAuditRepository,
}

#[async_trait::async_trait]
impl PublicationRepositoryContractHarness for Harness {
    type Uow = PostgresUnitOfWork;
    type Repository = PostgresPublicationRepository;
    type Changes = PostgresChangeRepository;
    type Settings = PostgresSettingsRepository;
    type Flags = PostgresFlagRepository;
    type Audits = PostgresAuditRepository;

    fn uow(&self) -> &Self::Uow {
        &self.uow
    }
    fn repository(&self) -> &Self::Repository {
        &self.repository
    }
    fn changes(&self) -> &Self::Changes {
        &self.changes
    }
    fn settings(&self) -> &Self::Settings {
        &self.settings
    }
    fn flags(&self) -> &Self::Flags {
        &self.flags
    }
    fn audits(&self) -> &Self::Audits {
        &self.audits
    }
    async fn begin_foreign(&self) -> Result<TxHandle, DomainError> {
        self.foreign_uow.begin(TransactionMode::ReadWrite).await
    }
}

#[allow(clippy::too_many_lines)]
async fn prepared_harness(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) -> Harness {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    database
        .verify_migrated_and_role_separation()
        .await
        .unwrap();

    // Seed the four contract admins directly via SQL (same pattern as change_repository).
    let admins = publication_repository_contract_admins();
    for (index, admin) in admins.iter().enumerate() {
        let mut digest = [0_u8; 32];
        digest[31] = 0x51 + u8::try_from(index).unwrap();
        sqlx::query(
            "INSERT INTO admins (
                 id, phone_key_id, phone_nonce, phone_ciphertext, phone_lookup_digest,
                 eligibility, security_epoch, created_by, created_at
             ) VALUES ($1, 'test', '\\x01', '\\x01', $2, 'active', 0, $3, '1970-01-01T00:00:00Z')",
        )
        .bind(admin.as_uuid())
        .bind(digest.as_slice())
        .bind(admins[0].as_uuid())
        .execute(database.admin_pool())
        .await
        .unwrap();
    }

    let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
    let foreign_uow = PostgresUnitOfWork::new(database.connect_runtime_pool(1).await.unwrap());

    // Seed settings used by the contract.
    let settings = PostgresSettingsRepository::new(uow.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    settings
        .seed(
            &mut tx,
            vec![
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-000000000064".parse().unwrap(),
                    admin::domain::settings::SettingKey::UploadMaxMb,
                    admin::domain::settings::SettingValue::Number(15),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-000000000066".parse().unwrap(),
                    admin::domain::settings::SettingKey::BuyerTempPhotoDays,
                    admin::domain::settings::SettingValue::Number(7),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-000000000067".parse().unwrap(),
                    admin::domain::settings::SettingKey::StudioTempUploadDays,
                    admin::domain::settings::SettingValue::Number(30),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-000000000068".parse().unwrap(),
                    admin::domain::settings::SettingKey::StudioAutoDraftDays,
                    admin::domain::settings::SettingValue::Number(1),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-000000000069".parse().unwrap(),
                    admin::domain::settings::SettingKey::BuyerMaxPermanentPhotos,
                    admin::domain::settings::SettingValue::Number(5),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-00000000006a".parse().unwrap(),
                    admin::domain::settings::SettingKey::UploadMinShortestEdgePx,
                    admin::domain::settings::SettingValue::Number(512),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-00000000006b".parse().unwrap(),
                    admin::domain::settings::SettingKey::GenerationMaxAttempts,
                    admin::domain::settings::SettingValue::Number(3),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                admin::ports::settings_repository::SettingVersion::new(
                    "019a53a0-5100-7000-8000-00000000006e".parse().unwrap(),
                    admin::domain::settings::SettingKey::AccountRecoveryDays,
                    admin::domain::settings::SettingValue::Number(30),
                    admins[0],
                    time::macros::datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
            ],
        )
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();

    Harness {
        repository: PostgresPublicationRepository::new(uow.clone()),
        changes: PostgresChangeRepository::new(uow.clone()),
        settings: PostgresSettingsRepository::new(uow.clone()),
        flags: PostgresFlagRepository::new(uow.clone()),
        audits: PostgresAuditRepository::new(uow.clone()),
        foreign_uow,
        uow,
    }
}

async fn close(harness: Harness) {
    harness.uow.pool().close().await;
    harness.foreign_uow.pool().close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn publication_repository_contract_postgres(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    publication_repository_contract(&harness).await;
    close(harness).await;
}

async fn complete_from_independent_connection(
    uow: &PostgresUnitOfWork,
    request: &PublicationRequest,
    version: VersionId,
) -> PublicationRequest {
    let repository = PostgresPublicationRepository::new(uow.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let completed = repository
        .complete(
            &mut tx,
            ExpectedPublicationState::from_request(request),
            version,
            time::macros::datetime!(2026-01-01 02:00 UTC),
        )
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    completed
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn independent_connections_complete_publication_once(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    publication_repository_contract(&harness).await;
    let request = PublicationRequest::from_stored(
        "019a53a0-5100-7000-8000-0000000000c8".parse().unwrap(),
        "019a53a0-5100-7000-8000-000000000001".parse().unwrap(),
        ChangeSubject::Setting(SettingKey::BuyerMaxPermanentPhotos),
        "019a53a0-5100-7000-8000-000000000002".parse().unwrap(),
        "019a53a0-5100-7000-8000-000000000003".parse().unwrap(),
        "019a53a0-5100-7000-8000-000000000004".parse().unwrap(),
        "019a53a0-5100-7000-8000-000000000069".parse().unwrap(),
        time::macros::datetime!(2026-01-01 02:00 UTC),
        "Asia/Tehran".to_owned(),
        "019a53a0-5100-7000-8000-000000000001"
            .parse::<AdminId>()
            .unwrap(),
        SecurityEpoch::new(0),
        "019a53a0-5100-7000-8000-000000000003".parse().unwrap(),
        None,
        false,
        PublicationState::Pending,
        None,
        None,
        None,
        None,
        None,
    );
    let mut tx = harness.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    harness
        .repository
        .request_or_retry(&mut tx, request.clone())
        .await
        .unwrap();
    harness.uow.commit(tx).await.unwrap();

    let version = "019a53a0-5100-7000-8000-0000000003e7"
        .parse::<VersionId>()
        .unwrap();
    let (http, worker) = tokio::join!(
        complete_from_independent_connection(&harness.uow, &request, version),
        complete_from_independent_connection(&harness.foreign_uow, &request, version),
    );
    assert_eq!(http.state(), PublicationState::Completed);
    assert_eq!(worker.state(), PublicationState::Completed);
    assert_eq!(http.completed_version_id(), Some(version));
    assert_eq!(worker.completed_version_id(), Some(version));

    let mut tx = harness.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let stored = harness
        .repository
        .for_change(&mut tx, request.change_id())
        .await
        .unwrap();
    harness.uow.rollback(tx).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].state(), PublicationState::Completed);
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn worker_and_http_publish_commit_one_effect(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_worker_and_http_publish_commit_one_effect(&harness).await;
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn aba_live_version_invalidates_approval(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_aba_live_version_invalidates_approval(&harness).await;
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn unrelated_subject_change_preserves_approval(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_unrelated_subject_change_preserves_approval(&harness).await;
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn stale_publication_state_rejects_stale_worker(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_unrelated_subject_change_preserves_approval(&harness).await;
    contract_stale_publication_state_rejects_stale_worker(&harness).await;
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn unknown_prerequisite_persists_blocked_reason(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_unknown_prerequisite_persists_blocked_reason(&harness).await;
    close(harness).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn overdue_effect_is_not_backdated(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let harness = prepared_harness(admin_pool_options, admin_options).await;
    contract_unknown_prerequisite_persists_blocked_reason(&harness).await;
    contract_overdue_effect_is_not_backdated(&harness).await;
    close(harness).await;
}
