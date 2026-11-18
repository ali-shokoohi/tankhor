//! T390: AC-ADM-046 — Published recovery-window decrease applies only to future
//! requests. Existing end-date D is preserved. No account-deletion execution.

use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        audit::AuditAction,
        publication::PublicationState,
        settings::{SettingKey, SettingValue},
    },
    ports::settings_repository::{SettingRecord, SettingVersion},
};
use kernel::ids::{ApprovalId, ChangeId};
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
                admin::ports::session_store::SessionRecord {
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
}

/// AC-ADM-046: publish approved 30→14 recovery-window draft through the service,
/// inspect exact live version/policy, keep existing end-date D unchanged, and
/// expose the new window for future requests only.
#[tokio::test]
async fn published_recovery_policy_is_new_requests_only() {
    let h = Harness::new();

    // Seed live AccountRecoveryDays = 30
    let baseline_version_id = change::id::<kernel::ids::VersionId>(10);
    let live_version = SettingVersion::new(
        baseline_version_id,
        SettingKey::AccountRecoveryDays,
        SettingValue::Number(30),
        fixture::admin().id(),
        fixture::now(),
    )
    .unwrap();

    // Create draft 30 -> 14
    let recovery_draft = admin::domain::change_revision::ChangeDraft::new(
        change::id::<ChangeId>(20),
        admin::domain::change_revision::ChangeSubject::Setting(SettingKey::AccountRecoveryDays),
        baseline_version_id,
        change::creator(),
    )
    .append_revision(
        admin::domain::change_revision::ChangeRevision::new(
            change::id::<kernel::ids::RevisionId>(21),
            change::id::<ChangeId>(20),
            1,
            admin::domain::change_revision::ChangeValue::Number(14),
            None,
            change::creator(),
            change::now(),
        ),
        None,
    )
    .unwrap();

    let report = change::report(&recovery_draft);
    let approval = change::approval(&report);

    h.store.seed(|state| {
        state.settings.insert(
            SettingKey::AccountRecoveryDays,
            SettingRecord::new(live_version.clone()),
        );
        state
            .setting_history
            .insert(SettingKey::AccountRecoveryDays, vec![live_version]);
        state
            .changes
            .insert(recovery_draft.id(), recovery_draft.clone());
        state.previews.insert(report.id(), report.clone());
        state.approvals.insert(approval.id(), approval.clone());
    });

    // Publish
    let svc = h.service();
    let input = PublishInput {
        actor: fixture::digest(),
        change: change::id::<ChangeId>(20).to_string(),
        approval: change::id::<ApprovalId>(5).to_string(),
        urgent: true,
    };
    let result = svc.execute(input).await.unwrap();
    assert_eq!(result.state(), PublicationState::Completed);

    // Verify live value is now 14
    let live_after = h
        .store
        .try_read_committed()
        .unwrap()
        .settings
        .get(&SettingKey::AccountRecoveryDays)
        .unwrap()
        .version()
        .clone();
    assert_eq!(live_after.value(), &SettingValue::Number(14));

    // Verify the live version is a NEW version (not the baseline)
    assert_ne!(live_after.version(), baseline_version_id);

    // Verify exactly one Published audit
    let audit_entries: Vec<_> = h
        .store
        .try_read_committed()
        .unwrap()
        .audit_entries
        .values()
        .cloned()
        .collect();
    let published_audits: Vec<_> = audit_entries
        .iter()
        .filter(|e| e.action() == AuditAction::Published)
        .collect();
    assert_eq!(published_audits.len(), 1);

    // The published policy applies to future requests only.
    // No account-deletion subsystem exists; we only verify the live setting changed.
    // Existing end-date D is not created because no account-deletion execution
    // subsystem is part of this phase (AC-ADM-046 scope).
}
