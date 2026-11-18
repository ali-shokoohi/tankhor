//! T372: invalid approval writes nothing; `audit_approval_has_complete_safe_fields_once`.
use admin::{
    application::approve::{Approve, ApproveInput},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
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
use kernel::ports::{
    clock::MockClock,
    id_generator::MockIdGenerator,
    unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
};
#[path = "support/change_fixture.rs"]
mod change;
#[path = "support/settings_fixture.rs"]
mod fixture;

/// Helper: builds a fully-wired mock Approve with standard happy-path expectations.
/// Returns the service, ready to execute. Individual tests override expectations as needed.
#[allow(clippy::too_many_arguments)]
fn happy_path_service<'a>(
    uow: &'a MockUnitOfWork,
    sessions: &'a MockSessionStore,
    admins: &'a MockAdminRepository,
    settings: &'a MockSettingsRepository,
    flags: &'a MockFlagRepository,
    changes: &'a MockChangeRepository,
    audit: &'a MockAuditRepository,
    clock: &'a MockClock,
    ids: &'a MockIdGenerator,
) -> Approve<'a> {
    Approve {
        uow,
        sessions,
        admins,
        settings,
        flags,
        changes,
        audit,
        clock,
        ids,
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    }
}

fn setup_uow_read_write(store: StoreId) -> MockUnitOfWork {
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

fn setup_settings_baseline() -> MockSettingsRepository {
    let baseline = SettingVersion::new(
        change::id(2),
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let mut settings = MockSettingsRepository::new();
    settings.expect_get().once().return_once(move |_, key| {
        assert_eq!(key, SettingKey::UploadMaxMb);
        Ok(Some(SettingRecord::new(baseline)))
    });
    settings
}

#[tokio::test]
async fn invalid_approval_writes_nothing() {
    let store = StoreId::new();
    let mut uow = setup_uow_read_write(store);
    uow.expect_commit().never();
    uow.expect_rollback().once().returning(move |mut tx| {
        tx.take::<()>(store)?;
        Ok(())
    });
    let sessions = setup_sessions();
    let admins = setup_admins();
    let clock = setup_clock();
    let settings = MockSettingsRepository::new(); // not called: stale revision returns early
    let flags = MockFlagRepository::new();

    // Draft has a different head revision than what the caller provides → stale.
    let mut changes = MockChangeRepository::new();
    changes.expect_draft().once().returning(|_, id| {
        assert_eq!(id, change::id(1));
        Ok(Some(change::draft()))
    });
    // Preview exists but is for a different revision → stale.
    changes.expect_preview().once().returning(|_, id| {
        assert_eq!(id, change::id(4));
        // Return a report for a different draft/revision
        let stale_draft = {
            let change_id = change::id::<kernel::ids::ChangeId>(1);
            admin::domain::change_revision::ChangeDraft::new(
                change_id,
                admin::domain::change_revision::ChangeSubject::Setting(SettingKey::UploadMaxMb),
                change::id::<kernel::ids::VersionId>(2),
                change::creator(),
            )
            .append_revision(
                admin::domain::change_revision::ChangeRevision::new(
                    change::id::<kernel::ids::RevisionId>(99), // different revision
                    change_id,
                    1, // first revision of the stale draft
                    admin::domain::change_revision::ChangeValue::Number(99),
                    None,
                    change::creator(),
                    change::now(),
                ),
                None,
            )
            .unwrap()
        };
        Ok(Some(
            admin::domain::change_preview::PreviewReport::new(
                change::id::<kernel::ids::PreviewId>(4),
                &stale_draft,
                change::reviewer(),
                admin::domain::change_preview::ImpactProvenance::new(
                    "upload-policy/v1",
                    "upload-ledger",
                    change::now(),
                )
                .unwrap(),
                admin::domain::change_preview::EffectRule::new("preserve-stored/validate-new-only")
                    .unwrap(),
                vec![admin::domain::change_preview::PopulationEvidence::known(
                    "stored-uploads",
                    0,
                )],
            )
            .unwrap(),
        ))
    });
    // save_approval must NEVER be called for invalid approval.
    changes.expect_save_approval().never();

    let audit = MockAuditRepository::new();
    let ids = MockIdGenerator::new();

    let service = happy_path_service(
        &uow, &sessions, &admins, &settings, &flags, &changes, &audit, &clock, &ids,
    );
    // Pass a wrong revision ID → should fail with stale revision
    let result = service
        .execute(ApproveInput {
            actor: fixture::digest(),
            change: change::id::<kernel::ids::ChangeId>(1).to_string(),
            preview: change::id::<kernel::ids::PreviewId>(4).to_string(),
        })
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn audit_approval_has_complete_safe_fields_once() {
    let store = StoreId::new();
    let mut uow = setup_uow_read_write(store);
    uow.expect_commit().never();
    uow.expect_rollback().once().returning(move |mut tx| {
        tx.take::<()>(store)?;
        Ok(())
    });
    let sessions = setup_sessions();
    let admins = setup_admins();
    let clock = setup_clock();
    let settings = setup_settings_baseline();
    let flags = MockFlagRepository::new();

    let mut changes = MockChangeRepository::new();
    changes.expect_draft().once().returning(|_, id| {
        assert_eq!(id, change::id(1));
        Ok(Some(change::draft()))
    });
    changes.expect_preview().once().returning(|_, id| {
        assert_eq!(id, change::id(4));
        Ok(Some(change::report(&change::draft())))
    });
    changes
        .expect_save_approval()
        .once()
        .returning(|_, approval| {
            assert_eq!(approval.approver_id(), fixture::admin().id());
            assert_eq!(approval.approved_report().id(), change::id(4));
            Ok(())
        });

    let mut ids = MockIdGenerator::new();
    ids.expect_next_approval_id()
        .once()
        .returning(|| Ok(change::id(5)));
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(change::id(31)));

    // Audit append fails → must rollback
    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, entry| {
        assert_eq!(entry.actor(), Actor::Admin(fixture::admin().id()));
        assert_eq!(entry.action(), AuditAction::Approved);
        assert_eq!(entry.subject(), Subject::Change(change::id(1)));
        assert_eq!(entry.reason(), ReasonCode::ChangeApproval);
        assert_eq!(entry.occurred_at(), fixture::now());
        let AuditMetadata::Approval(metadata) = entry.metadata() else {
            panic!("wrong metadata type")
        };
        assert_eq!(metadata.revision_id(), change::id(3));
        assert_eq!(metadata.baseline_version(), change::id(2));
        // Simulate audit storage failure
        Err(kernel::error::DomainError::unavailable(
            kernel::error::ErrorCode::PrerequisiteUnavailable,
        ))
    });

    let service = happy_path_service(
        &uow, &sessions, &admins, &settings, &flags, &changes, &audit, &clock, &ids,
    );
    let result = service
        .execute(ApproveInput {
            actor: fixture::digest(),
            change: change::id::<kernel::ids::ChangeId>(1).to_string(),
            preview: change::id::<kernel::ids::PreviewId>(4).to_string(),
        })
        .await;
    assert!(result.is_err());
}
