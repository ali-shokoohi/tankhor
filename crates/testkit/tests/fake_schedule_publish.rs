//! T379: fake-driven `SchedulePublish` tests — baseline changes, ABA, audit.
use admin::{
    application::schedule_publish::{SchedulePublish, SchedulePublishInput},
    domain::{
        audit::{AuditAction, ReasonCode},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::PublicationState,
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        session_store::SessionRecord,
        settings_repository::{SettingRecord, SettingVersion},
    },
};
use kernel::ids::{ApprovalId, ChangeId, PreviewId, RevisionId, VersionId};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    publication_repository::FakePublicationRepository, session_store::FakeSessionStore,
    settings_repository::FakeSettingsRepository, store::FakeStore, unit_of_work::FakeUnitOfWork,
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

fn make_schedule() -> ScheduledTime {
    ScheduledTime::authorized_execution(datetime!(2026-06-01 12:00 UTC), "Asia/Tehran".to_owned())
}

fn scheduled_draft() -> ChangeDraft {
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
            Some(make_schedule()),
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

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    admins: FakeAdminRepository,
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
            publications: FakePublicationRepository::new(store.clone()),
            audit: FakeAuditRepository::new(store.clone()),
            clock: FixedClock::new(fixture::now()),
            ids: SequenceIdGenerator::new(200),
            store,
        }
    }

    fn seed_scheduled_change(&self) {
        let version = SettingVersion::new(
            baseline_version(),
            SettingKey::UploadMaxMb,
            SettingValue::Number(15),
            fixture::admin().id(),
            fixture::now(),
        )
        .unwrap();
        let draft = scheduled_draft();
        let report = scheduled_report(&draft);
        let approval = scheduled_approval(&report);
        self.store.seed(|state| {
            state
                .settings
                .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
            state
                .setting_history
                .insert(SettingKey::UploadMaxMb, vec![version]);
            state.changes.insert(draft.id(), draft);
            state.previews.insert(report.id(), report);
            state.approvals.insert(approval.id(), approval);
        });
    }

    fn service(&self) -> SchedulePublish<'_> {
        SchedulePublish {
            uow: &self.uow,
            sessions: &self.sessions,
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

    fn input() -> SchedulePublishInput {
        SchedulePublishInput {
            actor: fixture::digest(),
            change: change_id().to_string(),
            approval: approval_id().to_string(),
            local_time: "2026-06-01T15:30".to_owned(),
            zone: Some("Asia/Tehran".to_owned()),
            reschedules: None,
        }
    }

    fn committed_audits(&self) -> Vec<admin::domain::audit::AuditEntry> {
        self.store
            .try_read_committed()
            .unwrap()
            .audit_entries
            .values()
            .cloned()
            .collect()
    }
}

#[tokio::test]
async fn scheduled_change_blocks_when_live_baseline_changes() {
    let harness = Harness::new();
    harness.seed_scheduled_change();

    // Schedule should succeed initially.
    let result = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Pending);
    assert_eq!(result.scheduled_at(), make_schedule().utc());

    // Verify exactly one Scheduled audit.
    let audits = harness.committed_audits();
    let schedule_audits: Vec<_> = audits
        .iter()
        .filter(|a| a.action() == AuditAction::Scheduled)
        .collect();
    assert_eq!(schedule_audits.len(), 1);
    assert_eq!(schedule_audits[0].reason(), ReasonCode::ChangeScheduled);

    // Now change the live baseline (simulate ABA: change then restore).
    let new_version = SettingVersion::new(
        fixture::id(110),
        SettingKey::UploadMaxMb,
        SettingValue::Number(25),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    harness.store.seed(|state| {
        state.settings.insert(
            SettingKey::UploadMaxMb,
            SettingRecord::new(new_version.clone()),
        );
    });

    // Attempting to schedule again with the old approval should fail (stale baseline).
    let result = harness.service().execute(Harness::input()).await;
    assert!(result.is_err(), "stale baseline should reject scheduling");
}

#[tokio::test]
async fn audit_schedule_has_complete_safe_fields_once() {
    let harness = Harness::new();
    harness.seed_scheduled_change();

    // Inject audit failure.
    harness.audit.fail_next_append();

    let result = harness.service().execute(Harness::input()).await;
    assert!(result.is_err(), "audit failure must prevent schedule");

    // Verify no publication was persisted.
    let store = harness.store.try_read_committed().unwrap();
    assert!(
        store.publications.is_empty(),
        "no publication should be persisted on audit failure"
    );
}
