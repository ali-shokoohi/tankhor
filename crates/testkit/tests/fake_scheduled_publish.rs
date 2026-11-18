//! T385: `ScheduledPublish` fake tests — epoch revalidation, overdue execution, cancellation.
use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        publication::{PublicationCancellationReason, PublicationState},
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::settings_repository::{SettingRecord, SettingVersion},
};
use kernel::ids::PublicationId;
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    publication_repository::FakePublicationRepository, settings_repository::FakeSettingsRepository,
    store::FakeStore, unit_of_work::FakeUnitOfWork,
};
use time::macros::datetime;

#[path = "support/settings_fixture.rs"]
mod fixture;

fn publication_id() -> PublicationId {
    fixture::id(200)
}

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    admins: FakeAdminRepository,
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
        });
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            settings: FakeSettingsRepository::new(store.clone()),
            flags: FakeFlagRepository::new(store.clone()),
            changes: FakeChangeRepository::new(store.clone()),
            publications: FakePublicationRepository::new(store.clone()),
            audit: FakeAuditRepository::new(store.clone()),
            clock: FixedClock::new(fixture::now()),
            ids: SequenceIdGenerator::new(300),
            store,
        }
    }

    fn seed_pending_scheduled(&self) {
        let schedule = ScheduledTime::authorized_execution(
            datetime!(2025-12-01 12:00 UTC), // In the past relative to fixture::now()
            "Asia/Tehran".to_owned(),
        );
        let version = SettingVersion::new(
            fixture::id(104),
            SettingKey::UploadMaxMb,
            SettingValue::Number(15),
            fixture::admin().id(),
            fixture::now(),
        )
        .unwrap();
        let draft = {
            use admin::domain::change_revision::{
                ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue,
            };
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
            use admin::domain::change_preview::{
                EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport,
            };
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
        let request = admin::domain::publication::PublicationRequest::new_scheduled(
            publication_id(),
            &fixture::admin(),
            &draft,
            &approval,
            &report,
            fixture::id(104),
            &schedule,
            None,
        )
        .unwrap();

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
            state.publications.insert(request.id(), request);
        });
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
async fn overdue_publication_rechecks_prerequisites_and_runs_once() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Completed);
    assert!(result.completed_at().is_some());

    // Verify live version was updated.
    let store = harness.store.try_read_committed().unwrap();
    let live = store.settings.get(&SettingKey::UploadMaxMb).unwrap();
    assert_ne!(
        live.version().version(),
        fixture::id::<kernel::ids::VersionId>(104)
    );

    // Verify exactly one Published audit.
    let published: Vec<_> = store
        .audit_entries
        .values()
        .filter(|a| a.action() == admin::domain::audit::AuditAction::Published)
        .collect();
    assert_eq!(published.len(), 1);
}

#[tokio::test]
async fn revoked_scheduler_cancels_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Revoke the scheduling admin.
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Revoked, SecurityEpoch::new(1));
    });

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
    assert_eq!(
        result.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminRevoked)
    );

    // Verify persisted cancellation.
    let store = harness.store.try_read_committed().unwrap();
    let req = store.publications.get(&publication_id()).unwrap();
    assert_eq!(req.state(), PublicationState::Cancelled);

    // Verify cancellation audit.
    let cancel_audits: Vec<_> = store
        .audit_entries
        .values()
        .filter(|a| a.action() == admin::domain::audit::AuditAction::ScheduledCancelled)
        .collect();
    assert_eq!(cancel_audits.len(), 1);

    // Verify no live change.
    let live = store.settings.get(&SettingKey::UploadMaxMb).unwrap();
    assert_eq!(
        live.version().version(),
        fixture::id::<kernel::ids::VersionId>(104)
    );
}

#[tokio::test]
async fn deactivated_scheduler_cancels_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Deactivated, SecurityEpoch::new(1));
    });

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
    assert_eq!(
        result.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminDeactivated)
    );

    let store = harness.store.try_read_committed().unwrap();
    let req = store.publications.get(&publication_id()).unwrap();
    assert_eq!(req.state(), PublicationState::Cancelled);
}

#[tokio::test]
async fn deactivated_then_reactivated_scheduler_cancels_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Deactivate then reactivate with advanced epoch.
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Active, SecurityEpoch::new(5));
    });

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
    assert_eq!(
        result.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged)
    );

    let store = harness.store.try_read_committed().unwrap();
    let req = store.publications.get(&publication_id()).unwrap();
    assert_eq!(req.state(), PublicationState::Cancelled);
}

#[tokio::test]
async fn unchanged_scheduler_epoch_executes_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Admin remains active with same epoch — should execute.
    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Completed);
}

#[tokio::test]
async fn scheduled_cancellation_is_audited_once_or_rolled_back() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Revoke admin.
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Revoked, SecurityEpoch::new(1));
    });

    // Inject audit failure.
    harness.audit.fail_next_append();

    let result = harness.service().execute(publication_id()).await;
    assert!(result.is_err());

    // Verify cancellation was rolled back — still pending.
    let store = harness.store.try_read_committed().unwrap();
    let req = store.publications.get(&publication_id()).unwrap();
    assert_eq!(req.state(), PublicationState::Pending);
}

#[tokio::test]
async fn recovered_scheduler_cancels_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Recover the scheduling admin (Recovering status).
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Recovering, SecurityEpoch::new(1));
    });

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
    assert_eq!(
        result.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged)
    );
}

#[tokio::test]
async fn revoked_then_restored_scheduler_cancels_publication() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Revoke then restore with advanced epoch.
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Active, SecurityEpoch::new(10));
    });

    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);
    assert_eq!(
        result.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged)
    );
}

#[tokio::test]
async fn cancelled_schedule_requires_different_admin() {
    let harness = Harness::new();
    harness.seed_pending_scheduled();

    // Cancel the publication first.
    harness.store.seed(|state| {
        let admin = state.admins.get_mut(&fixture::admin().id()).unwrap();
        *admin = AdminState::new(admin.id(), Eligibility::Revoked, SecurityEpoch::new(1));
    });
    let result = harness.service().execute(publication_id()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Cancelled);

    // Attempting to execute a cancelled publication should fail.
    let result = harness.service().execute(publication_id()).await;
    assert!(result.is_err(), "cancelled publication must not execute");
}
