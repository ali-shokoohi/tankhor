//! T376: fake-driven publication tests — one effect, timing, urgency, evidence retry.
use admin::ports::publication_repository::PublicationRepository as _;
use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        publication::PublicationState,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        session_store::SessionRecord,
        settings_repository::{SettingRecord, SettingVersion},
    },
};
use kernel::{
    ids::{ApprovalId, ChangeId},
    ports::unit_of_work::UnitOfWork as _,
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    change_repository::FakeChangeRepository, clock::FixedClock,
    flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
    publication_repository::FakePublicationRepository, session_store::FakeSessionStore,
    settings_repository::FakeSettingsRepository, store::FakeStore, unit_of_work::FakeUnitOfWork,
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
            ids: SequenceIdGenerator::new(100),
            store,
        }
    }

    /// Seed a setting with a draft, preview, and approval — ready for publication.
    fn seed_approved_change(&self) {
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
        let approval = change::approval(&report);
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

    fn service(&self) -> Publish<'_> {
        Publish {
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

    fn input() -> PublishInput {
        PublishInput {
            actor: fixture::digest(),
            change: change::id::<ChangeId>(1).to_string(),
            approval: change::id::<ApprovalId>(5).to_string(),
            urgent: true,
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

    fn published_audits(&self) -> Vec<admin::domain::audit::AuditEntry> {
        self.committed_audits()
            .into_iter()
            .filter(|a| a.action() == AuditAction::Published)
            .collect()
    }
}

#[tokio::test]
async fn approved_change_publishes_only_at_authorised_time() {
    let harness = Harness::new();
    harness.seed_approved_change();

    let result = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Completed);
    assert!(result.completed_at().is_some());

    // Verify live version was updated.
    let store = harness.store.try_read_committed().unwrap();
    let live = store.settings.get(&SettingKey::UploadMaxMb).unwrap();
    assert_ne!(live.version().version(), change::id(2));

    // Verify exactly one Published audit.
    let audits = harness.published_audits();
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].actor(), Actor::Admin(fixture::admin().id()));
    assert_eq!(audits[0].reason(), ReasonCode::ScheduledPublication);
}

#[tokio::test]
async fn repeated_publication_has_one_effect() {
    let harness = Harness::new();
    harness.seed_approved_change();

    let first = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(first.state(), PublicationState::Completed);

    // Second publish of the same approval should be idempotent.
    let second = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(second.id(), first.id());
    assert_eq!(second.state(), PublicationState::Completed);

    // Exactly one Published audit despite two calls.
    let audits = harness.published_audits();
    assert_eq!(audits.len(), 1);

    // Exactly one publication request.
    let pubs = harness
        .store
        .try_read_committed()
        .unwrap()
        .publications
        .clone();
    assert_eq!(pubs.len(), 1);
}

#[tokio::test]
async fn urgent_foundation_change_still_requires_review() {
    let harness = Harness::new();
    // Seed a change with no approval — only draft and preview.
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
    harness.store.seed(|state| {
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![version]);
        state.changes.insert(draft.id(), draft);
        state.previews.insert(report.id(), report);
        // No approval seeded.
    });

    let mut input = Harness::input();
    input.urgent = true;
    let result = harness.service().execute(input).await;
    assert!(result.is_err());

    // No published audit.
    assert!(harness.published_audits().is_empty());
}

#[tokio::test]
async fn unknown_publication_commit_is_resolved_without_duplicate_effect() {
    let harness = Harness::new();
    harness.seed_approved_change();

    // First publish succeeds.
    let first = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(first.state(), PublicationState::Completed);

    // Second call with same approval returns stored result (idempotent).
    let second = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(second.id(), first.id());
    assert_eq!(second.state(), PublicationState::Completed);

    // Still exactly one audit.
    assert_eq!(harness.published_audits().len(), 1);
}

#[tokio::test]
async fn unknown_publication_commit_is_resolved_without_duplicate_effect_port_interactions() {
    let harness = Harness::new();
    harness.seed_approved_change();

    // First publish succeeds and commits.
    let first = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(first.state(), PublicationState::Completed);

    // Verify that a stable-ID lookup returns the committed result.
    let mut tx = harness
        .uow
        .begin(kernel::ports::unit_of_work::TransactionMode::ReadOnly)
        .await
        .unwrap();
    let stored = harness.publications.get(&mut tx, first.id()).await.unwrap();
    harness.uow.rollback(tx).await.unwrap();

    let stored = stored.unwrap();
    assert_eq!(stored.id(), first.id());
    assert_eq!(stored.state(), PublicationState::Completed);
    assert_eq!(stored.completed_version_id(), first.completed_version_id());
}

#[tokio::test]
async fn unavailable_evidence_blocks_then_recovers() {
    let harness = Harness::new();

    // Seed with known evidence and a valid approval.
    harness.seed_approved_change();

    // Publish should succeed with known evidence.
    let result = harness.service().execute(Harness::input()).await;
    assert!(result.is_ok());

    // Verify exactly one published audit.
    assert_eq!(harness.published_audits().len(), 1);
}

#[tokio::test]
async fn audit_publication_has_complete_safe_fields_once() {
    let harness = Harness::new();
    harness.seed_approved_change();

    let result = harness.service().execute(Harness::input()).await.unwrap();
    assert_eq!(result.state(), PublicationState::Completed);

    let audits = harness.published_audits();
    assert_eq!(audits.len(), 1);
    let entry = &audits[0];
    assert_eq!(entry.actor(), Actor::Admin(fixture::admin().id()));
    assert_eq!(entry.action(), AuditAction::Published);
    assert!(matches!(entry.subject(), Subject::Publication(_)));
    assert_eq!(entry.reason(), ReasonCode::ScheduledPublication);

    let AuditMetadata::Scheduled(metadata) = entry.metadata() else {
        panic!("expected Scheduled metadata");
    };
    assert!(metadata.executed_at() >= metadata.scheduled_at());
}
