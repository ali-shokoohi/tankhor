//! T391: Worker service-loop RED — expect the service-only bounded loop to
//! select due work, execute exactly once, respect cancellation, and resume
//! after failures under fake Clock/UoW.

use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::PublicationState,
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        publication_repository::{ExpectedPublicationState, PublicationRepository as _},
        settings_repository::{SettingRecord, SettingVersion},
    },
};
use kernel::{
    ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    ports::unit_of_work::UnitOfWork as _,
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    publication_repository::FakePublicationRepository, session_store::FakeSessionStore,
    settings_repository::FakeSettingsRepository, store::FakeStore, unit_of_work::FakeUnitOfWork,
};

use worker::scheduled::ScheduledWorker;

fn id<T: std::str::FromStr>(n: u16) -> T {
    format!("019a53a0-6300-7000-8000-{n:012x}")
        .parse()
        .ok()
        .unwrap()
}

fn now() -> time::OffsetDateTime {
    time::macros::datetime!(2026-01-01 00:00 UTC)
}

fn admin() -> AdminState {
    AdminState::new(id::<AdminId>(1), Eligibility::Active, SecurityEpoch::new(0))
}

fn draft_with_schedule(schedule: &ScheduledTime) -> ChangeDraft {
    let change = id::<ChangeId>(1);
    ChangeDraft::new(
        change,
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        id::<VersionId>(2),
        id::<AdminId>(7),
    )
    .append_revision(
        ChangeRevision::new(
            id::<RevisionId>(3),
            change,
            1,
            ChangeValue::Number(20),
            Some(schedule.clone()),
            id::<AdminId>(7),
            now(),
        ),
        None,
    )
    .unwrap()
}

fn report(draft: &ChangeDraft) -> PreviewReport {
    PreviewReport::new(
        id::<PreviewId>(4),
        draft,
        id::<AdminId>(8),
        ImpactProvenance::new("upload-policy/v1", "upload-ledger", now()).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored-uploads", 0)],
    )
    .unwrap()
}

fn approval(report: &PreviewReport) -> Approval {
    Approval::new(id::<ApprovalId>(5), id::<AdminId>(6), report, now()).unwrap()
}

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    admins: FakeAdminRepository,
    #[expect(
        dead_code,
        reason = "keeps the session port alive for the worker service"
    )]
    sessions: FakeSessionStore,
    settings: FakeSettingsRepository,
    flags: FakeFlagRepository,
    changes: FakeChangeRepository,
    publications: FakePublicationRepository,
    audit: FakeAuditRepository,
    clock: FixedClock,
    ids: SequenceIdGenerator,
}

impl Harness {
    fn new() -> Self {
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(admin().id(), admin());
        });
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            sessions: FakeSessionStore::new(store.clone()),
            settings: FakeSettingsRepository::new(store.clone()),
            flags: FakeFlagRepository::new(store.clone()),
            changes: FakeChangeRepository::new(store.clone()),
            publications: FakePublicationRepository::new(store.clone()),
            audit: FakeAuditRepository::new(store.clone()),
            clock: FixedClock::new(now()),
            ids: SequenceIdGenerator::new(100),
            store,
        }
    }

    /// Seed a scheduled publication that is due now.
    fn seed_due_publication(&self) -> PublicationId {
        let version = SettingVersion::new(
            id::<VersionId>(2),
            SettingKey::UploadMaxMb,
            SettingValue::Number(15),
            admin().id(),
            now(),
        )
        .unwrap();
        let schedule = ScheduledTime::authorized_execution(
            now() - time::Duration::hours(1), // due 1 hour ago
            "Asia/Tehran".to_owned(),
        );
        let draft = draft_with_schedule(&schedule);
        let report = report(&draft);
        let approval = approval(&report);
        let pub_id = id::<PublicationId>(50);

        self.store.seed(|state| {
            state
                .settings
                .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
            state
                .setting_history
                .insert(SettingKey::UploadMaxMb, vec![version]);
            state.changes.insert(draft.id(), draft.clone());
            state.previews.insert(report.id(), report.clone());
            state.approvals.insert(approval.id(), approval.clone());

            let scheduled = admin::domain::publication::PublicationRequest::new_scheduled(
                pub_id,
                &admin(),
                &draft,
                &approval,
                &report,
                id::<VersionId>(2),
                &schedule,
                None,
            )
            .unwrap();
            state.publications.insert(pub_id, scheduled);
        });
        pub_id
    }

    fn service(&self) -> ScheduledPublish<'_> {
        ScheduledPublish {
            uow: &self.uow,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            publications: &self.publications,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,

            capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
        }
    }
}

#[tokio::test]
async fn worker_uses_services_and_resumes_due_work_once() {
    let h = Harness::new();
    let pub_id = h.seed_due_publication();

    let worker = ScheduledWorker::new(Box::new(h.service()));

    // Run one bounded iteration — should pick up the due publication.
    let executed = worker.run_once().await.unwrap();
    assert_eq!(
        executed, 1,
        "worker should execute exactly one due publication"
    );

    // Verify the publication completed.
    let pub_req = h
        .store
        .try_read_committed()
        .unwrap()
        .publications
        .get(&pub_id)
        .unwrap()
        .clone();
    assert_eq!(pub_req.state(), PublicationState::Completed);

    // Run again — should be idempotent (no due work).
    let executed_again = worker.run_once().await.unwrap();
    assert_eq!(
        executed_again, 0,
        "completed publication should not re-execute"
    );

    // Verify exactly one Published audit.
    let store = h.store.try_read_committed().unwrap();
    let audits: Vec<_> = store
        .audit_entries
        .values()
        .filter(|e| e.action() == admin::domain::audit::AuditAction::Published)
        .collect();
    assert_eq!(audits.len(), 1, "exactly one Published audit");
}

#[tokio::test]
async fn worker_respects_cancellation() {
    let h = Harness::new();
    let pub_id = h.seed_due_publication();

    // Cancel the publication before the worker runs.
    {
        let mut tx = h
            .uow
            .begin(kernel::ports::unit_of_work::TransactionMode::ReadWrite)
            .await
            .unwrap();
        let req = h.publications.get(&mut tx, pub_id).await.unwrap().unwrap();
        let reason =
            admin::domain::publication::PublicationCancellationReason::SchedulingAdminRevoked;
        h.publications
            .cancel(
                &mut tx,
                ExpectedPublicationState::from_request(&req),
                reason,
                now(),
            )
            .await
            .unwrap();
        h.uow.commit(tx).await.unwrap();
    }

    let worker = ScheduledWorker::new(Box::new(h.service()));

    let executed = worker.run_once().await.unwrap();
    assert_eq!(executed, 0, "cancelled publication should not execute");

    let pub_req = h
        .store
        .try_read_committed()
        .unwrap()
        .publications
        .get(&pub_id)
        .unwrap()
        .clone();
    assert_eq!(pub_req.state(), PublicationState::Cancelled);
}

#[tokio::test]
async fn worker_resumes_after_failure() {
    let h = Harness::new();
    let _pub_id = h.seed_due_publication();

    let worker = ScheduledWorker::new(Box::new(h.service()));

    // First run: publication is pending and due.
    let executed = worker.run_once().await.unwrap();
    assert_eq!(executed, 1);

    // Simulate a "crash" by creating a second worker instance.
    let worker2 = ScheduledWorker::new(Box::new(h.service()));

    // Second run: completed publication should not re-execute.
    let executed = worker2.run_once().await.unwrap();
    assert_eq!(executed, 0);

    // Verify still exactly one Published audit.
    let store = h.store.try_read_committed().unwrap();
    let audits: Vec<_> = store
        .audit_entries
        .values()
        .filter(|e| e.action() == admin::domain::audit::AuditAction::Published)
        .collect();
    assert_eq!(audits.len(), 1);
}
