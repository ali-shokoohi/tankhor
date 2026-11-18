//! T460: failed/unknown/not-delivered readiness performs zero live-flag writes and zero
//! success audits; permitted typed passing evidence performs exactly one of each.
use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        audit::{Actor, AuditAction, ReasonCode, Subject},
        change_approval::Approval,
        change_preview::PreviewReport,
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        flag::FlagKey,
        flag_readiness::{
            CapabilityEvidence, CapabilityEvidenceSource, ControlledCapabilityEvidence,
        },
        publication::PublicationRequest,
    },
    ports::{
        admin_repository::MockAdminRepository,
        audit_repository::MockAuditRepository,
        change_repository::MockChangeRepository,
        flag_repository::{FlagRecord, FlagVersion, MockFlagRepository},
        publication_repository::MockPublicationRepository,
        session_store::MockSessionStore,
        settings_repository::MockSettingsRepository,
    },
};
use kernel::{
    error::ErrorCode,
    ids::{ApprovalId, ChangeId, PreviewId},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
#[path = "support/change_fixture.rs"]
mod change;
#[path = "support/settings_fixture.rs"]
mod fixture;

const KEY: FlagKey = FlagKey::PartnerWidgetApi;

fn draft() -> ChangeDraft {
    ChangeDraft::new(
        change::id(1),
        ChangeSubject::Flag(KEY),
        change::id(2),
        change::creator(),
    )
    .append_revision(
        ChangeRevision::new(
            change::id(3),
            change::id(1),
            1,
            ChangeValue::Boolean(true),
            None,
            change::creator(),
            fixture::now(),
        ),
        None,
    )
    .unwrap()
}

fn report(draft: &ChangeDraft, evidence: CapabilityEvidence) -> PreviewReport {
    controlled(evidence)
        .source()
        .snapshot()
        .fresh_report(
            change::id::<PreviewId>(4),
            draft,
            KEY,
            change::reviewer(),
            fixture::now(),
        )
        .unwrap()
}

fn controlled(evidence: CapabilityEvidence) -> ControlledCapabilityEvidence {
    let controlled = ControlledCapabilityEvidence::new();
    controlled.set(KEY, evidence);
    controlled
}

fn approval(evidence: CapabilityEvidence) -> Approval {
    Approval::new(
        change::id::<ApprovalId>(5),
        change::id(6),
        &report(&draft(), evidence),
        fixture::now(),
    )
    .unwrap()
}

fn immediate(evidence: CapabilityEvidence) -> PublicationRequest {
    let draft = draft();
    let report = report(&draft, evidence);
    let approval = approval(evidence);
    PublicationRequest::new_immediate(
        change::id(50),
        &fixture::admin(),
        &draft,
        &approval,
        &report,
        change::id(2),
        fixture::now(),
        true,
    )
    .unwrap()
}

fn input() -> PublishInput {
    PublishInput {
        actor: fixture::digest(),
        change: change::id::<ChangeId>(1).to_string(),
        approval: change::id::<ApprovalId>(5).to_string(),
        urgent: true,
    }
}

struct Ports {
    uow: MockUnitOfWork,
    sessions: MockSessionStore,
    admins: MockAdminRepository,
    settings: MockSettingsRepository,
    flags: MockFlagRepository,
    changes: MockChangeRepository,
    publications: MockPublicationRepository,
    audit: MockAuditRepository,
    clock: MockClock,
    ids: MockIdGenerator,
    capabilities: CapabilityEvidenceSource,
}

impl Ports {
    fn new(evidence: CapabilityEvidence, commits: bool) -> Self {
        let store = StoreId::new();
        let mut uow = MockUnitOfWork::new();
        uow.expect_begin().once().returning(move |mode| {
            assert_eq!(mode, TransactionMode::ReadWrite);
            Ok(TxHandle::new(store, mode, ()))
        });
        if commits {
            uow.expect_commit().once().returning(move |mut tx| {
                tx.take::<()>(store)?;
                Ok(())
            });
            uow.expect_rollback().never();
        } else {
            uow.expect_commit().never();
            uow.expect_rollback().once().returning(move |mut tx| {
                tx.take::<()>(store)?;
                Ok(())
            });
        }
        let mut sessions = MockSessionStore::new();
        sessions
            .expect_lookup()
            .once()
            .returning(|_, _| Ok(Some(fixture::session())));
        let mut admins = MockAdminRepository::new();
        admins
            .expect_get()
            .once()
            .returning(|_, _| Ok(Some(fixture::admin())));
        let mut clock = MockClock::new();
        clock.expect_now().once().returning(|| Ok(fixture::now()));
        let mut changes = MockChangeRepository::new();
        changes
            .expect_draft()
            .once()
            .returning(|_, _| Ok(Some(draft())));
        changes
            .expect_approval()
            .once()
            .returning(move |_, _| Ok(Some(approval(evidence))));
        let mut flags = MockFlagRepository::new();
        flags.expect_get().once().returning(|_, key| {
            assert_eq!(key, KEY);
            Ok(Some(FlagRecord::new(FlagVersion::new(
                change::id(2),
                KEY,
                false,
                fixture::admin().id(),
                fixture::now(),
            ))))
        });
        let mut publications = MockPublicationRepository::new();
        publications
            .expect_for_change()
            .once()
            .returning(|_, _| Ok(vec![]));
        let mut ids = MockIdGenerator::new();
        ids.expect_next_publication_id()
            .once()
            .returning(|| Ok(change::id(50)));
        Self {
            uow,
            sessions,
            admins,
            settings: MockSettingsRepository::new(),
            flags,
            changes,
            publications,
            audit: MockAuditRepository::new(),
            clock,
            ids,
            capabilities: controlled(evidence).source(),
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
            capabilities: &self.capabilities,
        }
    }
}

#[tokio::test]
async fn failed_readiness_writes_no_live_flag_or_success_audit() {
    for evidence in [
        CapabilityEvidence::new(false, None),
        CapabilityEvidence::new(true, None),
        CapabilityEvidence::new(true, Some(false)),
    ] {
        // Unconfigured flag writes, publication writes and audit appends panic if called.
        let ports = Ports::new(evidence, false);
        let error = ports.service().execute(input()).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    }
}

#[tokio::test]
async fn permitted_fixture_readiness_writes_one_version_and_one_safe_audit() {
    let evidence = CapabilityEvidence::new(true, Some(true));
    let mut ports = Ports::new(evidence, true);
    ports
        .publications
        .expect_request_or_retry()
        .once()
        .returning(|_, request| Ok(request));
    ports
        .publications
        .expect_lock()
        .once()
        .returning(move |_, _| Ok(Some(immediate(evidence))));
    ports
        .publications
        .expect_complete()
        .once()
        .returning(move |_, _, version, completed_at| {
            let mut request = immediate(evidence);
            request.mark_completed(version, completed_at).unwrap();
            Ok(request)
        });
    ports
        .ids
        .expect_next_version_id()
        .once()
        .returning(|| Ok(change::id(60)));
    ports
        .ids
        .expect_next_audit_id()
        .once()
        .returning(|| Ok(change::id(61)));
    ports
        .flags
        .expect_append_version()
        .once()
        .returning(|_, version| {
            assert_eq!(version.key(), KEY);
            assert!(version.value());
            assert_eq!(version.version(), change::id(60));
            Ok(())
        });
    ports
        .flags
        .expect_set_live()
        .once()
        .returning(|_, key, expected, next| {
            assert_eq!(key, KEY);
            assert_eq!(expected, Some(change::id(2)));
            assert_eq!(next, change::id(60));
            Ok(())
        });
    ports.audit.expect_append().once().returning(|_, entry| {
        assert_eq!(entry.actor(), Actor::Admin(fixture::admin().id()));
        assert_eq!(entry.action(), AuditAction::Published);
        assert_eq!(entry.reason(), ReasonCode::ScheduledPublication);
        assert!(matches!(entry.subject(), Subject::Publication(_)));
        Ok(())
    });

    let published = ports.service().execute(input()).await.unwrap();
    assert_eq!(published.id(), change::id(50));
}
