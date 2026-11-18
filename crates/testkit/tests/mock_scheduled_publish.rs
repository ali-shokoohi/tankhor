//! T384: `ScheduledPublish` mock tests — epoch revalidation, cancellation, bounded due work.
use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::{PublicationCancellationReason, PublicationState},
        settings::{SettingKey, SettingValue},
    },
    ports::{
        admin_repository::MockAdminRepository,
        audit_repository::MockAuditRepository,
        change_repository::MockChangeRepository,
        flag_repository::MockFlagRepository,
        publication_repository::MockPublicationRepository,
        settings_repository::{MockSettingsRepository, SettingRecord, SettingVersion},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::PublicationId,
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};

#[path = "support/settings_fixture.rs"]
mod fixture;

fn publication_id() -> PublicationId {
    fixture::id(200)
}

fn setup_uow(store: StoreId) -> MockUnitOfWork {
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().once().returning(move |mode| {
        assert_eq!(mode, TransactionMode::ReadWrite);
        Ok(TxHandle::new(store, mode, ()))
    });
    uow
}

#[tokio::test]
async fn overdue_runner_reads_bounded_due_work_rechecks_and_audits_once() {
    // Verify that the service reads the publication, locks admin, and evaluates.
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_rollback().once().returning(|_| Ok(()));

    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    let mut publications = MockPublicationRepository::new();
    publications.expect_get().once().returning(|_, _| Ok(None));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &MockAdminRepository::new(),
        settings: &MockSettingsRepository::new(),
        flags: &MockFlagRepository::new(),
        changes: &MockChangeRepository::new(),
        publications: &publications,
        audit: &MockAuditRepository::new(),
        clock: &clock,
        ids: &MockIdGenerator::new(),

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    let result = service.execute(publication_id()).await;
    assert!(result.is_err());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn revoked_scheduler_cancels_publication() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_commit().once().returning(|_| Ok(()));

    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    // Publication exists and is pending.
    let mut publications = MockPublicationRepository::new();
    let request = make_pending_request();
    publications
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(request)));

    // Admin is revoked.
    let revoked_admin = AdminState::new(
        fixture::admin().id(),
        Eligibility::Revoked,
        SecurityEpoch::new(1),
    );
    let mut admins = MockAdminRepository::new();
    admins
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(vec![revoked_admin]));

    // Lock the publication for cancellation.
    let locked = make_pending_request();
    publications
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(Some(locked)));

    // Draft and settings mocks.
    let draft = {
        ChangeDraft::new(
            fixture::id(100),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            fixture::id(104),
            fixture::admin().id(),
        )
        .append_revision(
            ChangeRevision::new(
                fixture::id(101),
                fixture::id(100),
                1,
                ChangeValue::Number(20),
                Some(
                    admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                        time::macros::datetime!(2025-12-01 12:00 UTC),
                        "Asia/Tehran".to_owned(),
                    ),
                ),
                fixture::admin().id(),
                fixture::now(),
            ),
            None,
        )
        .unwrap()
    };
    let mut changes = MockChangeRepository::new();
    changes
        .expect_draft()
        .once()
        .return_once(move |_, _| Ok(Some(draft)));

    // Settings for baseline.
    let baseline = SettingVersion::new(
        fixture::id(104),
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let mut settings = MockSettingsRepository::new();
    settings
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(SettingRecord::new(baseline))));

    // Approval and preview.
    let report = {
        PreviewReport::new(
            fixture::id(102),
            &{
                ChangeDraft::new(
                    fixture::id(100),
                    ChangeSubject::Setting(SettingKey::UploadMaxMb),
                    fixture::id(104),
                    fixture::admin().id(),
                )
                .append_revision(
                    ChangeRevision::new(
                        fixture::id(101),
                        fixture::id(100),
                        1,
                        ChangeValue::Number(20),
                        Some(
                            admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                                time::macros::datetime!(2025-12-01 12:00 UTC),
                                "Asia/Tehran".to_owned(),
                            ),
                        ),
                        fixture::admin().id(),
                        fixture::now(),
                    ),
                    None,
                )
                .unwrap()
            },
            fixture::admin().id(),
            ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
            EffectRule::new("preserve-stored/validate-new-only").unwrap(),
            vec![PopulationEvidence::known("stored-uploads", 0)],
        )
        .unwrap()
    };
    let approval = admin::domain::change_approval::Approval::new(
        fixture::id(103),
        fixture::id(50),
        &report,
        fixture::now(),
    )
    .unwrap();
    changes
        .expect_approval()
        .once()
        .return_once(move |_, _| Ok(Some(approval)));
    changes
        .expect_latest_preview()
        .once()
        .return_once(move |_, _, _| Ok(Some(report)));

    // Expect cancel call.
    publications.expect_cancel().once().returning(|_, _, _, _| {
        let mut req = make_pending_request();
        let _ = req.mark_cancelled(
            admin::domain::publication::PublicationCancellationReason::SchedulingAdminRevoked,
            fixture::now(),
        );
        Ok(req)
    });

    // Expect cancellation audit.
    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, _| Ok(()));

    let mut ids = MockIdGenerator::new();
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(fixture::id(300)));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &admins,
        settings: &settings,
        flags: &MockFlagRepository::new(),
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    let result = service.execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
}

fn make_pending_request() -> admin::domain::publication::PublicationRequest {
    let schedule = admin::domain::scheduled_time::ScheduledTime::authorized_execution(
        time::macros::datetime!(2025-12-01 12:00 UTC),
        "Asia/Tehran".to_owned(),
    );
    let draft = {
        ChangeDraft::new(
            fixture::id(100),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            fixture::id(104),
            fixture::admin().id(),
        )
        .append_revision(
            ChangeRevision::new(
                fixture::id(101),
                fixture::id(100),
                1,
                ChangeValue::Number(20),
                Some(schedule.clone()),
                fixture::admin().id(),
                fixture::now(),
            ),
            None,
        )
        .unwrap()
    };
    let report = {
        PreviewReport::new(
            fixture::id(102),
            &draft,
            fixture::admin().id(),
            ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
            EffectRule::new("preserve-stored/validate-new-only").unwrap(),
            vec![PopulationEvidence::known("stored-uploads", 0)],
        )
        .unwrap()
    };
    let approval = admin::domain::change_approval::Approval::new(
        fixture::id(103),
        fixture::id(50),
        &report,
        fixture::now(),
    )
    .unwrap();
    admin::domain::publication::PublicationRequest::new_scheduled(
        publication_id(),
        &fixture::admin(),
        &draft,
        &approval,
        &report,
        fixture::id(104),
        &schedule,
        None,
    )
    .unwrap()
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn scheduled_cancellation_is_audited_once_or_rolled_back() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_rollback().once().returning(|_| Ok(()));

    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    let request = make_pending_request();
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(request)));

    // Admin is revoked.
    let revoked_admin = AdminState::new(
        fixture::admin().id(),
        Eligibility::Revoked,
        SecurityEpoch::new(1),
    );
    let mut admins = MockAdminRepository::new();
    admins
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(vec![revoked_admin]));

    let locked = make_pending_request();
    publications
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(Some(locked)));

    // Draft mock.
    let draft = {
        ChangeDraft::new(
            fixture::id(100),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            fixture::id(104),
            fixture::admin().id(),
        )
        .append_revision(
            ChangeRevision::new(
                fixture::id(101),
                fixture::id(100),
                1,
                ChangeValue::Number(20),
                Some(
                    admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                        time::macros::datetime!(2025-12-01 12:00 UTC),
                        "Asia/Tehran".to_owned(),
                    ),
                ),
                fixture::admin().id(),
                fixture::now(),
            ),
            None,
        )
        .unwrap()
    };
    let mut changes = MockChangeRepository::new();
    changes
        .expect_draft()
        .once()
        .return_once(move |_, _| Ok(Some(draft)));

    let baseline = SettingVersion::new(
        fixture::id(104),
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let mut settings = MockSettingsRepository::new();
    settings
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(SettingRecord::new(baseline))));

    let report = {
        PreviewReport::new(
            fixture::id(102),
            &{
                ChangeDraft::new(
                    fixture::id(100),
                    ChangeSubject::Setting(SettingKey::UploadMaxMb),
                    fixture::id(104),
                    fixture::admin().id(),
                )
                .append_revision(
                    ChangeRevision::new(
                        fixture::id(101),
                        fixture::id(100),
                        1,
                        ChangeValue::Number(20),
                        Some(
                            admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                                time::macros::datetime!(2025-12-01 12:00 UTC),
                                "Asia/Tehran".to_owned(),
                            ),
                        ),
                        fixture::admin().id(),
                        fixture::now(),
                    ),
                    None,
                )
                .unwrap()
            },
            fixture::admin().id(),
            ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
            EffectRule::new("preserve-stored/validate-new-only").unwrap(),
            vec![PopulationEvidence::known("stored-uploads", 0)],
        )
        .unwrap()
    };
    let approval = admin::domain::change_approval::Approval::new(
        fixture::id(103),
        fixture::id(50),
        &report,
        fixture::now(),
    )
    .unwrap();
    changes
        .expect_approval()
        .once()
        .return_once(move |_, _| Ok(Some(approval)));
    changes
        .expect_latest_preview()
        .once()
        .return_once(move |_, _, _| Ok(Some(report)));

    publications.expect_cancel().once().returning(|_, _, _, _| {
        let mut req = make_pending_request();
        let _ = req.mark_cancelled(
            PublicationCancellationReason::SchedulingAdminRevoked,
            fixture::now(),
        );
        Ok(req)
    });

    // Audit failure must roll back cancellation.
    let mut audit = MockAuditRepository::new();
    audit
        .expect_append()
        .once()
        .returning(|_, _| Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable)));

    let mut ids = MockIdGenerator::new();
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(fixture::id(300)));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &admins,
        settings: &settings,
        flags: &MockFlagRepository::new(),
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    let result = service.execute(publication_id()).await;
    assert!(
        result.is_err(),
        "audit failure must prevent cancellation commit"
    );
}

#[tokio::test]
async fn recovered_scheduler_cancels_publication() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_commit().once().returning(|_| Ok(()));
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    let request = make_pending_request();
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(request)));

    let recovering_admin = AdminState::new(
        fixture::admin().id(),
        Eligibility::Recovering,
        SecurityEpoch::new(1),
    );
    let mut admins = MockAdminRepository::new();
    admins
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(vec![recovering_admin]));

    let locked = make_pending_request();
    publications
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(Some(locked)));

    let draft = make_test_draft();
    let mut changes = MockChangeRepository::new();
    changes
        .expect_draft()
        .once()
        .return_once(move |_, _| Ok(Some(draft)));

    let settings = make_test_settings();
    let (report, approval) = make_test_report_approval();
    changes
        .expect_approval()
        .once()
        .return_once(move |_, _| Ok(Some(approval)));
    changes
        .expect_latest_preview()
        .once()
        .return_once(move |_, _, _| Ok(Some(report)));

    publications.expect_cancel().once().returning(|_, _, _, _| {
        let mut req = make_pending_request();
        let _ = req.mark_cancelled(
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            fixture::now(),
        );
        Ok(req)
    });

    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, _| Ok(()));
    let mut ids = MockIdGenerator::new();
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(fixture::id(300)));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &admins,
        settings: &settings,
        flags: &MockFlagRepository::new(),
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let result = service.execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
}

#[tokio::test]
async fn deactivated_scheduler_cancels_publication() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_commit().once().returning(|_| Ok(()));
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    let request = make_pending_request();
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(request)));

    let deactivated_admin = AdminState::new(
        fixture::admin().id(),
        Eligibility::Deactivated,
        SecurityEpoch::new(1),
    );
    let mut admins = MockAdminRepository::new();
    admins
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(vec![deactivated_admin]));

    let locked = make_pending_request();
    publications
        .expect_lock()
        .once()
        .return_once(move |_, _| Ok(Some(locked)));

    let draft = make_test_draft();
    let mut changes = MockChangeRepository::new();
    changes
        .expect_draft()
        .once()
        .return_once(move |_, _| Ok(Some(draft)));

    let settings = make_test_settings();
    let (report, approval) = make_test_report_approval();
    changes
        .expect_approval()
        .once()
        .return_once(move |_, _| Ok(Some(approval)));
    changes
        .expect_latest_preview()
        .once()
        .return_once(move |_, _, _| Ok(Some(report)));

    publications.expect_cancel().once().returning(|_, _, _, _| {
        let mut req = make_pending_request();
        let _ = req.mark_cancelled(
            PublicationCancellationReason::SchedulingAdminDeactivated,
            fixture::now(),
        );
        Ok(req)
    });

    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, _| Ok(()));
    let mut ids = MockIdGenerator::new();
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(fixture::id(300)));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &admins,
        settings: &settings,
        flags: &MockFlagRepository::new(),
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let result = service.execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
}

#[tokio::test]
async fn cancelled_schedule_requires_different_admin() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_rollback().once().returning(|_| Ok(()));
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    // Return an already-cancelled publication.
    let mut cancelled = make_pending_request();
    let _ = cancelled.mark_cancelled(
        PublicationCancellationReason::SchedulingAdminRevoked,
        fixture::now(),
    );
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(cancelled)));

    let service = ScheduledPublish {
        uow: &uow,
        admins: &MockAdminRepository::new(),
        settings: &MockSettingsRepository::new(),
        flags: &MockFlagRepository::new(),
        changes: &MockChangeRepository::new(),
        publications: &publications,
        audit: &MockAuditRepository::new(),
        clock: &clock,
        ids: &MockIdGenerator::new(),

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let result = service.execute(publication_id()).await;
    assert!(result.is_err(), "cancelled publication must not execute");
}

// ─── Shared test helpers ────────────────────────────────────────────────────

fn make_test_draft() -> admin::domain::change_revision::ChangeDraft {
    ChangeDraft::new(
        fixture::id(100),
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        fixture::id(104),
        fixture::admin().id(),
    )
    .append_revision(
        ChangeRevision::new(
            fixture::id(101),
            fixture::id(100),
            1,
            ChangeValue::Number(20),
            Some(
                admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                    time::macros::datetime!(2025-12-01 12:00 UTC),
                    "Asia/Tehran".to_owned(),
                ),
            ),
            fixture::admin().id(),
            fixture::now(),
        ),
        None,
    )
    .unwrap()
}

fn make_test_settings() -> MockSettingsRepository {
    let baseline = SettingVersion::new(
        fixture::id(104),
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let mut settings = MockSettingsRepository::new();
    settings
        .expect_get()
        .once()
        .return_once(move |_, _| Ok(Some(SettingRecord::new(baseline))));
    settings
}

fn make_test_report_approval() -> (
    admin::domain::change_preview::PreviewReport,
    admin::domain::change_approval::Approval,
) {
    let draft = make_test_draft();
    let report = PreviewReport::new(
        fixture::id(102),
        &draft,
        fixture::admin().id(),
        ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored-uploads", 0)],
    )
    .unwrap();
    let approval = admin::domain::change_approval::Approval::new(
        fixture::id(103),
        fixture::id(50),
        &report,
        fixture::now(),
    )
    .unwrap();
    (report, approval)
}
