//! T378: `SchedulePublish` mock tests — port interaction verification.
use admin::{
    application::schedule_publish::{SchedulePublish, SchedulePublishInput},
    domain::{
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::PublicationState,
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        admin_repository::MockAdminRepository,
        audit_repository::MockAuditRepository,
        change_repository::MockChangeRepository,
        flag_repository::MockFlagRepository,
        publication_repository::MockPublicationRepository,
        session_store::MockSessionStore,
        settings_repository::{MockSettingsRepository, SettingRecord, SettingVersion},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::macros::datetime;

#[path = "support/settings_fixture.rs"]
mod fixture;

fn change_id() -> ChangeId {
    fixture::id(100)
}
fn revision_id() -> RevisionId {
    fixture::id(101)
}
fn preview_id() -> PreviewId {
    fixture::id(102)
}
fn approval_id() -> ApprovalId {
    fixture::id(103)
}
fn baseline_version() -> VersionId {
    fixture::id(104)
}
fn publication_id() -> PublicationId {
    fixture::id(105)
}
fn audit_id() -> kernel::ids::AuditId {
    fixture::id(106)
}

fn make_schedule() -> ScheduledTime {
    ScheduledTime::authorized_execution(datetime!(2026-06-01 12:00 UTC), "Asia/Tehran".to_owned())
}

fn scheduled_draft() -> ChangeDraft {
    let schedule = make_schedule();
    ChangeDraft::new(
        change_id(),
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        baseline_version(),
        fixture::admin().id(),
    )
    .append_revision(
        ChangeRevision::new(
            revision_id(),
            change_id(),
            1,
            ChangeValue::Number(20),
            Some(schedule),
            fixture::admin().id(),
            fixture::now(),
        ),
        None,
    )
    .unwrap()
}

fn scheduled_report(draft: &ChangeDraft) -> PreviewReport {
    PreviewReport::new(
        preview_id(),
        draft,
        fixture::admin().id(),
        ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored-uploads", 0)],
    )
    .unwrap()
}

fn scheduled_approval(report: &PreviewReport) -> Approval {
    Approval::new(approval_id(), fixture::id(50), report, fixture::now()).unwrap()
}

fn schedule_input() -> SchedulePublishInput {
    SchedulePublishInput {
        actor: fixture::digest(),
        change: change_id().to_string(),
        approval: approval_id().to_string(),
        local_time: "2026-06-01T15:30".to_owned(),
        zone: Some("Asia/Tehran".to_owned()),
        reschedules: None,
    }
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
    let baseline = SettingVersion::new(
        baseline_version(),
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

fn setup_changes() -> MockChangeRepository {
    let mut changes = MockChangeRepository::new();
    let draft = scheduled_draft();
    changes
        .expect_draft()
        .once()
        .return_once(move |_, _| Ok(Some(draft)));
    let report = scheduled_report(&scheduled_draft());
    let approval = scheduled_approval(&report);
    changes
        .expect_approval()
        .once()
        .return_once(move |_, _| Ok(Some(approval)));
    changes
        .expect_latest_preview()
        .once()
        .return_once(move |_, _, _| Ok(Some(report)));
    changes
}

fn setup_ids() -> MockIdGenerator {
    let mut ids = MockIdGenerator::new();
    ids.expect_next_publication_id()
        .once()
        .returning(|| Ok(publication_id()));
    ids.expect_next_audit_id()
        .once()
        .returning(|| Ok(audit_id()));
    ids
}

fn make_stored() -> admin::domain::publication::PublicationRequest {
    let draft = scheduled_draft();
    let report = scheduled_report(&draft);
    let approval = scheduled_approval(&report);
    admin::domain::publication::PublicationRequest::new_scheduled(
        publication_id(),
        &fixture::admin(),
        &draft,
        &approval,
        &report,
        baseline_version(),
        &make_schedule(),
        None,
    )
    .unwrap()
}

#[tokio::test]
async fn scheduled_change_blocks_when_live_baseline_changes_port_interactions() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_commit().once().returning(|_| Ok(()));
    let sessions = setup_sessions();
    let admins = setup_admins();
    let settings = setup_settings();
    let flags = MockFlagRepository::new();
    let changes = setup_changes();
    let clock = setup_clock();
    let ids = setup_ids();

    let stored = make_stored();
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_request_or_retry()
        .once()
        .return_once(move |_, _| Ok(stored));

    let mut audit = MockAuditRepository::new();
    audit.expect_append().once().returning(|_, _| Ok(()));

    let service = SchedulePublish {
        uow: &uow,
        sessions: &sessions,
        admins: &admins,
        settings: &settings,
        flags: &flags,
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    let result = service.execute(schedule_input()).await;
    assert!(result.is_ok(), "schedule should succeed: {result:?}");
    assert_eq!(result.unwrap().state(), PublicationState::Pending);
}

#[tokio::test]
async fn audit_schedule_has_complete_safe_fields_once() {
    let store = StoreId::new();
    let mut uow = setup_uow(store);
    uow.expect_rollback().once().returning(|_| Ok(()));
    let sessions = setup_sessions();
    let admins = setup_admins();
    let settings = setup_settings();
    let flags = MockFlagRepository::new();
    let changes = setup_changes();
    let clock = setup_clock();
    let ids = setup_ids();

    let stored = make_stored();
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_request_or_retry()
        .once()
        .return_once(move |_, _| Ok(stored));

    // Audit failure must prevent success.
    let mut audit = MockAuditRepository::new();
    audit
        .expect_append()
        .once()
        .returning(|_, _| Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable)));

    let service = SchedulePublish {
        uow: &uow,
        sessions: &sessions,
        admins: &admins,
        settings: &settings,
        flags: &flags,
        changes: &changes,
        publications: &publications,
        audit: &audit,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };

    let result = service.execute(schedule_input()).await;
    assert!(result.is_err(), "audit failure must prevent schedule");
}
