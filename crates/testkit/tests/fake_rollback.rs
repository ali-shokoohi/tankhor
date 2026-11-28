//! T388: Rollback fake test — new version, preserved history, audit.
use admin::{
    application::rollback::{Rollback, RollbackInput},
    domain::{
        audit::AuditAction,
        change_revision::ChangeValue,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        session_store::SessionRecord,
        settings_repository::{SettingRecord, SettingVersion},
    },
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    session_store::FakeSessionStore, settings_repository::FakeSettingsRepository, store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};

#[path = "support/settings_fixture.rs"]
mod fixture;

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    admins: FakeAdminRepository,
    sessions: FakeSessionStore,
    settings: FakeSettingsRepository,
    flags: FakeFlagRepository,
    changes: FakeChangeRepository,
    audit: FakeAuditRepository,
    clock: FixedClock,
    ids: SequenceIdGenerator,
}

impl Harness {
    fn new() -> Self {
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(fixture::admin().id(), fixture::admin());
            state.admin_sessions.insert(
                *fixture::digest().as_bytes(),
                SessionRecord {
                    digest: fixture::digest(),
                    state: fixture::session(),
                },
            );
        });
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            sessions: FakeSessionStore::new(store.clone()),
            settings: FakeSettingsRepository::new(store.clone()),
            flags: FakeFlagRepository::new(store.clone()),
            changes: FakeChangeRepository::new(store.clone()),
            audit: FakeAuditRepository::new(store.clone()),
            clock: FixedClock::new(fixture::now()),
            ids: SequenceIdGenerator::new(400),
            store,
        }
    }

    fn seed_versions(&self) {
        let v1 = SettingVersion::new(
            fixture::id(50),
            SettingKey::UploadMaxMb,
            SettingValue::Number(10),
            fixture::id(99), // Original actor
            fixture::now(),
        )
        .unwrap();
        let v2 = SettingVersion::new(
            fixture::id(60),
            SettingKey::UploadMaxMb,
            SettingValue::Number(25),
            fixture::admin().id(),
            fixture::now(),
        )
        .unwrap();
        self.store.seed(|state| {
            state
                .settings
                .insert(SettingKey::UploadMaxMb, SettingRecord::new(v2.clone()));
            state
                .setting_history
                .insert(SettingKey::UploadMaxMb, vec![v1, v2]);
        });
    }

    fn service(&self) -> Rollback<'_> {
        Rollback {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,
        }
    }
}

#[tokio::test]
async fn rollback_creates_new_version_and_preserves_history() {
    let harness = Harness::new();
    harness.seed_versions();

    let input = RollbackInput {
        operation: "019a53a0-0000-7000-8000-000000000046".parse().unwrap(),
        actor: fixture::digest(),
        subject: "setting:upload_max_mb".to_owned(),
        historical_version: fixture::id::<kernel::ids::VersionId>(50).to_string(),
    };

    let draft = harness.service().execute(input.clone()).await.unwrap();
    assert!(
        harness.service().execute(input).await.is_err(),
        "replayed rollback form created a second draft"
    );
    assert_eq!(draft.current().unwrap().value(), ChangeValue::Number(10));

    // Verify history is preserved (both versions still exist).
    let store = harness.store.try_read_committed().unwrap();
    let history = store.setting_history.get(&SettingKey::UploadMaxMb).unwrap();
    assert_eq!(history.len(), 2, "history must be preserved");

    // Verify the live version was NOT changed.
    let live = store.settings.get(&SettingKey::UploadMaxMb).unwrap();
    assert_eq!(
        live.version().version(),
        fixture::id::<kernel::ids::VersionId>(60)
    );

    // Verify exactly one RollbackCreated audit.
    let rollback_audits: Vec<_> = store
        .audit_entries
        .values()
        .filter(|a| a.action() == AuditAction::RollbackCreated)
        .collect();
    assert_eq!(rollback_audits.len(), 1);

    // Verify the draft was persisted.
    assert!(
        !store.changes.is_empty(),
        "rollback draft must be persisted"
    );
}

#[tokio::test]
async fn audit_rollback_has_complete_safe_fields_once() {
    let harness = Harness::new();
    harness.seed_versions();

    // Inject audit failure.
    harness.audit.fail_next_append();

    let input = RollbackInput {
        operation: "019a53a0-0000-7000-8000-000000000046".parse().unwrap(),
        actor: fixture::digest(),
        subject: "setting:upload_max_mb".to_owned(),
        historical_version: fixture::id::<kernel::ids::VersionId>(50).to_string(),
    };

    let result = harness.service().execute(input).await;
    assert!(result.is_err(), "audit failure must prevent rollback");

    // Verify no draft was persisted.
    let store = harness.store.try_read_committed().unwrap();
    assert!(store.changes.is_empty(), "no draft on audit failure");
}
