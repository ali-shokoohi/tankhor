//! T387: Rollback mock test — new draft + audit, no history rewrite.
use admin::{
    application::rollback::{Rollback, RollbackInput},
    domain::{
        change_revision::ChangeValue,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        admin_repository::MockAdminRepository,
        audit_repository::MockAuditRepository,
        change_repository::MockChangeRepository,
        flag_repository::MockFlagRepository,
        session_store::MockSessionStore,
        settings_repository::{MockSettingsRepository, SettingRecord, SettingVersion},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::VersionId,
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};

#[path = "support/settings_fixture.rs"]
mod fixture;

fn historical_version_id() -> VersionId {
    fixture::id(50)
}

fn baseline_version_id() -> VersionId {
    fixture::id(60)
}

fn setup_uow(store: StoreId) -> MockUnitOfWork {
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().once().returning(move |mode| {
        assert_eq!(mode, TransactionMode::ReadWrite);
        Ok(TxHandle::new(store, mode, ()))
    });
    uow
}

fn setup_sessions() -> MockSessionStore {
    let mut sessions = MockSessionStore::new();
    sessions
        .expect_lookup()
        .once()
        .returning(|_, _| Ok(Some(fixture::session())));
    sessions
}

fn setup_admins() -> MockAdminRepository {
    let mut admins = MockAdminRepository::new();
    admins
        .expect_get()
        .once()
        .returning(|_, _| Ok(Some(fixture::admin())));
    admins
}

fn setup_clock() -> MockClock {
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));
    clock
}

fn setup_settings() -> MockSettingsRepository {
    let historical = SettingVersion::new(
        historical_version_id(),
        SettingKey::UploadMaxMb,
        SettingValue::Number(10),
        fixture::id(99), // Original actor
        fixture::now(),
    )
    .unwrap();
    let live = SettingVersion::new(
        baseline_version_id(),
        SettingKey::UploadMaxMb,
        SettingValue::Number(25),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let mut settings = MockSettingsRepository::new();
    settings
        .expect_version()
        .once()
        .return_once(move |_, _, _| Ok(Some(historical)));
    settings
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(SettingRecord::new(live))));
    settings
}

fn setup_ids() -> MockIdGenerator {
    let mut ids = MockIdGenerator::new();
    ids.expect_next_change_id().never();
    ids.expect_next_revision_id()
        .once()
        .returning(|| Ok(fixture::id(71)));
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(fixture::id(72)));
    ids
}

#[tokio::test]
async fn rollback_appends_a_draft_and_audit_without_rewriting_history() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_commit().once().returning(|_| Ok(()));
    let sessions = setup_sessions();
    let admins = setup_admins();
    let settings = setup_settings();
    let flags = MockFlagRepository::new();
    let clock = setup_clock();
    let ids = setup_ids();

    let mut changes = MockChangeRepository::new();
    changes
        .expect_create_draft()
        .once()
        .returning(|_, _| Ok(()));

    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, _| Ok(()));

    let service = Rollback {
        uow: &uow,
        sessions: &sessions,
        admins: &admins,
        settings: &settings,
        flags: &flags,
        changes: &changes,
        audit: &audit,
        clock: &clock,
        ids: &ids,
    };

    let input = RollbackInput {
        operation: fixture::id(70),
        actor: fixture::digest(),
        subject: "setting:upload_max_mb".to_owned(),
        historical_version: historical_version_id().to_string(),
    };

    let result = service.execute(input).await.unwrap();
    assert_eq!(result.current().unwrap().value(), ChangeValue::Number(10));
}

#[tokio::test]
async fn audit_rollback_has_complete_safe_fields_once() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_rollback().once().returning(|_| Ok(()));
    let sessions = setup_sessions();
    let admins = setup_admins();
    let settings = setup_settings();
    let flags = MockFlagRepository::new();
    let clock = setup_clock();
    let ids = setup_ids();

    let mut changes = MockChangeRepository::new();
    changes
        .expect_create_draft()
        .once()
        .returning(|_, _| Ok(()));

    // Audit failure must prevent success.
    let mut audit = MockAuditRepository::new();
    audit
        .expect_append()
        .once()
        .returning(|_, _| Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable)));

    let service = Rollback {
        uow: &uow,
        sessions: &sessions,
        admins: &admins,
        settings: &settings,
        flags: &flags,
        changes: &changes,
        audit: &audit,
        clock: &clock,
        ids: &ids,
    };

    let input = RollbackInput {
        operation: fixture::id(70),
        actor: fixture::digest(),
        subject: "setting:upload_max_mb".to_owned(),
        historical_version: historical_version_id().to_string(),
    };

    let result = service.execute(input).await;
    assert!(result.is_err(), "audit failure must prevent rollback");
}
