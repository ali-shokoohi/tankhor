//! T373: approval binds current preview revision and baseline; `audit_approval_has_complete_safe_fields_once`.
use admin::{
    application::approve::{Approve, ApproveInput},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        change_revision::{ChangeRevision, ChangeValue},
        settings::{SettingKey, SettingValue},
    },
    ports::{
        session_store::SessionRecord,
        settings_repository::{SettingRecord, SettingVersion},
    },
};
use kernel::ids::{ChangeId, PreviewId};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    session_store::FakeSessionStore, settings_repository::FakeSettingsRepository, store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
#[path = "support/change_fixture.rs"]
mod change;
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
            ids: SequenceIdGenerator::new(100),
            store,
        }
    }

    /// Seed a setting with a draft and preview report, ready for approval.
    fn seed_change(&self) {
        let version = SettingVersion::new(
            change::id(2),
            SettingKey::UploadMaxMb,
            SettingValue::Number(15),
            fixture::admin().id(),
            fixture::now(),
        )
        .unwrap();
        let draft = change::draft();
        let report = change::report(&draft);
        self.store.seed(|state| {
            state
                .settings
                .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
            state
                .setting_history
                .insert(SettingKey::UploadMaxMb, vec![version]);
            state.changes.insert(draft.id(), draft);
            state.previews.insert(report.id(), report);
        });
    }

    fn service(&self) -> Approve<'_> {
        Approve {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,
            capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
        }
    }

    fn input() -> ApproveInput {
        ApproveInput {
            actor: fixture::digest(),
            change: change::id::<ChangeId>(1).to_string(),
            preview: change::id::<PreviewId>(4).to_string(),
        }
    }
}

#[tokio::test]
async fn approval_binds_current_preview_revision_and_baseline() {
    let harness = Harness::new();
    harness.seed_change();

    let approval = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(approval.approver_id(), fixture::admin().id());
    assert_eq!(approval.approved_report().id(), change::id(4));
    assert_eq!(approval.approved_report().revision_id(), change::id(3));
    assert_eq!(approval.approved_report().baseline_version(), change::id(2));

    // Verify exactly one approval audit event.
    let audits = harness
        .store
        .try_read_committed()
        .unwrap()
        .audit_entries
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let approval_audits: Vec<_> = audits
        .iter()
        .filter(|a| a.action() == AuditAction::Approved)
        .collect();
    assert_eq!(approval_audits.len(), 1);
    let entry = approval_audits[0];
    assert_eq!(entry.actor(), Actor::Admin(fixture::admin().id()));
    assert_eq!(entry.subject(), Subject::Change(change::id(1)));
    assert_eq!(entry.reason(), ReasonCode::ChangeApproval);
    let AuditMetadata::Approval(metadata) = entry.metadata() else {
        panic!("wrong metadata type")
    };
    assert_eq!(metadata.revision_id(), change::id(3));
    assert_eq!(metadata.baseline_version(), change::id(2));
    assert_eq!(metadata.preview_id(), change::id(4));
}

#[tokio::test]
async fn stale_preview_is_rejected() {
    let harness = Harness::new();
    harness.seed_change();

    // Advance the draft to a new revision, making the preview stale.
    let draft = change::draft();
    let new_revision = ChangeRevision::new(
        change::id(50),
        change::id(1),
        2,
        ChangeValue::Number(25),
        None,
        change::creator(),
        fixture::now(),
    );
    let updated = draft.append_revision(new_revision, draft.head()).unwrap();
    harness.store.seed(|state| {
        state.changes.insert(updated.id(), updated);
    });

    let result = harness.service().execute(Harness::input()).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn unavailable_evidence_blocks_approval() {
    let harness = Harness::new();
    // Seed a change with unavailable evidence in the preview.
    let version = SettingVersion::new(
        change::id(2),
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();
    let draft = change::draft();
    let report = admin::domain::change_preview::PreviewReport::new(
        change::id::<PreviewId>(4),
        &draft,
        change::reviewer(),
        admin::domain::change_preview::ImpactProvenance::new(
            "upload-policy/v1",
            "upload-ledger",
            fixture::now(),
        )
        .unwrap(),
        admin::domain::change_preview::EffectRule::new("preserve-stored/validate-new-only")
            .unwrap(),
        vec![admin::domain::change_preview::PopulationEvidence::unavailable("stored-uploads")],
    )
    .unwrap();
    harness.store.seed(|state| {
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![version]);
        state.changes.insert(draft.id(), draft);
        state.previews.insert(report.id(), report);
    });

    let result = harness.service().execute(Harness::input()).await;
    assert!(result.is_err());

    // No approval audit should exist.
    let audits = harness
        .store
        .try_read_committed()
        .unwrap()
        .audit_entries
        .values()
        .cloned()
        .collect::<Vec<_>>();
    assert!(audits.iter().all(|a| a.action() != AuditAction::Approved));
}

#[tokio::test]
async fn audit_approval_has_complete_safe_fields_once() {
    let harness = Harness::new();
    harness.seed_change();

    let approval = harness.service().execute(Harness::input()).await.unwrap();

    // Exactly one audit event for the approval.
    let audits = harness
        .store
        .try_read_committed()
        .unwrap()
        .audit_entries
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let approval_audits: Vec<_> = audits
        .iter()
        .filter(|a| a.action() == AuditAction::Approved)
        .collect();
    assert_eq!(approval_audits.len(), 1);

    let entry = approval_audits[0];
    assert_eq!(entry.actor(), Actor::Admin(fixture::admin().id()));
    assert_eq!(entry.action(), AuditAction::Approved);
    assert_eq!(entry.subject(), Subject::Change(change::id(1)));
    assert_eq!(entry.reason(), ReasonCode::ChangeApproval);
    assert_eq!(entry.occurred_at(), fixture::now());

    // Verify the approval is persisted.
    let stored = harness
        .store
        .try_read_committed()
        .unwrap()
        .approvals
        .values()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id(), approval.id());
}
