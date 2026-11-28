//! T461: flag changes follow the shared reviewed workflow; blocked readiness keeps flags OFF.
use admin::{
    application::{
        approve::{Approve, ApproveInput},
        preview::{Preview, PreviewEvidence, PreviewInput},
        publish::{Publish, PublishInput},
        rollback::{Rollback, RollbackInput},
        save_draft::{SaveDraft, SaveDraftInput, ScheduleInput},
        schedule_publish::{SchedulePublish, SchedulePublishInput},
        scheduled_publish::ScheduledPublish,
    },
    domain::{
        audit::{AuditAction, ReasonCode},
        change_approval::Approval,
        change_preview::{ImpactProvenance, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        flag::{FlagKey, launch_flags},
        flag_readiness::{
            CapabilityEvidence, CapabilityEvidenceSource, CapabilityReadiness,
            ControlledCapabilityEvidence, Enablement, ReadinessStatus,
        },
        publication::{PublicationBlockedReason, PublicationState},
    },
    ports::{
        flag_repository::{FlagRecord, FlagVersion},
        session_store::SessionRecord,
    },
};
use kernel::{
    error::ErrorCode,
    ids::{ApprovalId, ChangeId, PreviewId, RevisionId, VersionId},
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

const KEY: FlagKey = FlagKey::PartnerWidgetApi;

/// A pure Delivered+Pass calculation is not evidence: services assess the trusted source, which
/// here is the default `NotDelivered`, so Approve rejects. Acceptance with Delivered+Pass evidence
/// is `service_chain_enables_flag_with_trusted_delivered_pass_evidence`.
#[tokio::test]
async fn registered_flag_service_path_cannot_consume_delivered_pass_fixture() {
    let h = Harness::new();
    h.store.seed(|state| {
        let version = Harness::off_version(KEY);
        state.flags.insert(KEY, FlagRecord::new(version.clone()));
        state.flag_history.insert(KEY, vec![version]);
    });
    let draft = SaveDraft {
        uow: &h.uow,
        sessions: &h.sessions,
        admins: &h.admins,
        settings: &h.settings,
        flags: &h.flags,
        changes: &h.changes,
        audit: &h.audit,
        clock: &h.clock,
        ids: &h.ids,
    }
    .execute(SaveDraftInput {
        actor: fixture::digest(),
        change: None,
        subject: ChangeSubject::Flag(KEY),
        value: ChangeValue::Boolean(true),
        reason: ReasonCode::DraftChange,
        expected_head: None,
        schedule: None,
    })
    .await
    .unwrap();
    let passing = CapabilityReadiness::evaluate(
        KEY,
        draft.head().unwrap(),
        draft.baseline_version(),
        ImpactProvenance::new(
            "flag-capability-readiness/v1",
            "registered-capability-evidence",
            fixture::now(),
        )
        .unwrap(),
        CapabilityEvidence::new(true, Some(true)),
    );
    assert_eq!(passing.status(), ReadinessStatus::Ready);
    // PreviewEvidence has no Capability variant or other test-only readiness input.
    // Exercise its actual supported flag path without seeding a preview or approval.
    let preview = h
        .preview()
        .execute(PreviewInput {
            actor: fixture::digest(),
            change: draft.id().to_string(),
            revision: draft.head().unwrap().to_string(),
            evidence: PreviewEvidence::None,
        })
        .await
        .unwrap();
    assert_eq!(
        preview.report.readiness(),
        Some(ReadinessStatus::NotDelivered)
    );
    let error = h
        .approve()
        .execute(ApproveInput {
            actor: fixture::digest(),
            change: draft.id().to_string(),
            preview: preview.report.id().to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    h.assert_rejected_without_effects(KEY);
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
    controlled: ControlledCapabilityEvidence,
    source: CapabilityEvidenceSource,
    production: bool,
}

impl Harness {
    /// Services read test-controlled typed evidence, one source shared by every service.
    fn new() -> Self {
        Self::build(false)
    }

    /// Services are wired exactly like production: the code-owned all-`NotDelivered` registry.
    fn production() -> Self {
        Self::build(true)
    }

    fn build(production: bool) -> Self {
        let controlled = ControlledCapabilityEvidence::new();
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
            source: controlled.source(),
            controlled,
            production,
            store,
        }
    }

    fn capabilities(&self) -> &CapabilityEvidenceSource {
        if self.production {
            CapabilityEvidenceSource::registered()
        } else {
            &self.source
        }
    }

    fn off_version(key: FlagKey) -> FlagVersion {
        FlagVersion::new(
            change::id(2),
            key,
            false,
            fixture::admin().id(),
            fixture::now(),
        )
    }

    fn enable_draft(key: FlagKey) -> ChangeDraft {
        ChangeDraft::new(
            change::id(1),
            ChangeSubject::Flag(key),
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

    fn seed_flag_and_draft(&self, key: FlagKey) -> ChangeDraft {
        let version = Self::off_version(key);
        let draft = Self::enable_draft(key);
        self.store.seed(|state| {
            state.flags.insert(key, FlagRecord::new(version.clone()));
            state.flag_history.insert(key, vec![version]);
            state.changes.insert(draft.id(), draft.clone());
        });
        draft
    }

    fn seed_reviewed(&self, key: FlagKey, evidence: CapabilityEvidence) -> ReadinessStatus {
        let draft = self.seed_flag_and_draft(key);
        self.controlled.set(key, evidence);
        let report = self
            .source
            .snapshot()
            .fresh_report(
                change::id::<PreviewId>(4),
                &draft,
                key,
                change::reviewer(),
                fixture::now(),
            )
            .unwrap();
        let status = report.readiness().unwrap();
        let approval = Approval::new(
            change::id::<ApprovalId>(5),
            change::id(6),
            &report,
            fixture::now(),
        )
        .unwrap();
        self.store.seed(|state| {
            state.previews.insert(report.id(), report);
            state.approvals.insert(approval.id(), approval);
        });
        status
    }

    fn seed_live_flag(&self, key: FlagKey) {
        let version = Self::off_version(key);
        self.store.seed(|state| {
            state.flags.insert(key, FlagRecord::new(version.clone()));
            state.flag_history.insert(key, vec![version]);
        });
    }

    async fn save_enable_draft(&self, key: FlagKey) -> ChangeDraft {
        self.save_enable_draft_at(key, None).await
    }

    async fn save_scheduled_draft(&self, key: FlagKey) -> ChangeDraft {
        self.save_enable_draft_at(
            key,
            Some(ScheduleInput {
                local: "2026-06-01T15:30".to_owned(),
                zone: Some("Asia/Tehran".to_owned()),
            }),
        )
        .await
    }

    async fn save_enable_draft_at(
        &self,
        key: FlagKey,
        schedule: Option<ScheduleInput>,
    ) -> ChangeDraft {
        SaveDraft {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,
        }
        .execute(SaveDraftInput {
            actor: fixture::digest(),
            change: None,
            subject: ChangeSubject::Flag(key),
            value: ChangeValue::Boolean(true),
            reason: ReasonCode::DraftChange,
            expected_head: None,
            schedule,
        })
        .await
        .unwrap()
    }

    async fn preview_report(&self, draft: &ChangeDraft) -> PreviewReport {
        self.preview()
            .execute(PreviewInput {
                actor: fixture::digest(),
                change: draft.id().to_string(),
                revision: draft.head().unwrap().to_string(),
                evidence: PreviewEvidence::None,
            })
            .await
            .unwrap()
            .report
    }

    async fn approve_report(
        &self,
        draft: &ChangeDraft,
        report: &PreviewReport,
    ) -> Result<Approval, kernel::error::DomainError> {
        self.approve()
            .execute(ApproveInput {
                actor: fixture::digest(),
                change: draft.id().to_string(),
                preview: report.id().to_string(),
            })
            .await
    }

    fn publish_approval(
        &self,
        draft: &ChangeDraft,
        approval: &Approval,
    ) -> impl std::future::Future<
        Output = Result<admin::domain::publication::PublicationRequest, kernel::error::DomainError>,
    > + '_ {
        let input = PublishInput {
            actor: fixture::digest(),
            change: draft.id().to_string(),
            approval: approval.id().to_string(),
            urgent: true,
        };
        async move { self.publish().execute(input).await }
    }

    /// Nothing was published: live OFF, immutable history and approval-free audit trail intact.
    fn assert_not_enabled(&self, key: FlagKey) {
        let committed = self.store.try_read_committed().unwrap();
        assert!(!self.live_value(key), "{} must stay OFF", key.as_str());
        assert_eq!(committed.flags[&key].version().version(), change::id(2));
        assert_eq!(committed.flag_history[&key].len(), 1, "history unchanged");
        assert!(
            committed
                .publications
                .values()
                .all(|p| p.state() != PublicationState::Completed),
            "no successful publication"
        );
        assert_eq!(self.audits(AuditAction::Published), 0);
    }

    fn preview(&self) -> Preview<'_> {
        Preview {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,
            capabilities: self.capabilities(),
        }
    }

    fn approve(&self) -> Approve<'_> {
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
            capabilities: self.capabilities(),
        }
    }

    fn publish(&self) -> Publish<'_> {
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
            capabilities: self.capabilities(),
        }
    }

    fn schedule(&self) -> SchedulePublish<'_> {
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
            capabilities: self.capabilities(),
        }
    }

    fn scheduled(&self) -> ScheduledPublish<'_> {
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
            capabilities: self.capabilities(),
        }
    }

    async fn schedule_approval(
        &self,
        draft: &ChangeDraft,
        approval: &Approval,
    ) -> Result<admin::domain::publication::PublicationRequest, kernel::error::DomainError> {
        self.schedule()
            .execute(SchedulePublishInput {
                actor: fixture::digest(),
                change: draft.id().to_string(),
                approval: approval.id().to_string(),
                local_time: "2026-06-01T15:30".to_owned(),
                zone: Some("Asia/Tehran".to_owned()),
                reschedules: None,
            })
            .await
    }

    fn rollback(&self) -> Rollback<'_> {
        Rollback {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            settings: &self.settings,
            flags: &self.flags,
            changes: &self.changes,
            audit: &self.audit,
            clock: &self.clock,
            ids: &self.ids,
        }
    }

    fn publish_input() -> PublishInput {
        PublishInput {
            actor: fixture::digest(),
            change: change::id::<ChangeId>(1).to_string(),
            approval: change::id::<ApprovalId>(5).to_string(),
            urgent: true,
        }
    }

    fn live_value(&self, key: FlagKey) -> bool {
        self.store.try_read_committed().unwrap().flags[&key]
            .version()
            .value()
    }

    fn history_len(&self, key: FlagKey) -> usize {
        self.store.try_read_committed().unwrap().flag_history[&key].len()
    }

    /// A rejected `NotDelivered` approval leaves no approval, publication, Approved/Published
    /// audit or state transition; the live flag is still the original immutable OFF version.
    fn assert_rejected_without_effects(&self, key: FlagKey) {
        let committed = self.store.try_read_committed().unwrap();
        assert!(committed.approvals.is_empty(), "no approval persisted");
        assert!(
            committed.publications.is_empty(),
            "no publication persisted"
        );
        assert!(!self.live_value(key), "{} must stay OFF", key.as_str());
        assert_eq!(committed.flags[&key].version().version(), change::id(2));
        let history = &committed.flag_history[&key];
        assert_eq!(history.len(), 1, "history unchanged");
        assert_eq!(history[0].version(), change::id(2));
        assert!(!history[0].value());
        assert_eq!(self.audits(AuditAction::Approved), 0);
        assert_eq!(self.audits(AuditAction::Published), 0);
    }

    fn audits(&self, action: AuditAction) -> usize {
        self.store
            .try_read_committed()
            .unwrap()
            .audit_entries
            .values()
            .filter(|entry| entry.action() == action)
            .count()
    }
}

#[tokio::test]
async fn flag_changes_use_versioned_review_and_history() {
    let harness = Harness::new();
    let status = harness.seed_reviewed(KEY, CapabilityEvidence::new(true, Some(true)));
    assert_eq!(status, ReadinessStatus::Ready);
    assert!(!harness.live_value(KEY));

    let publication = harness
        .publish()
        .execute(Harness::publish_input())
        .await
        .unwrap();
    assert_eq!(publication.state(), PublicationState::Completed);
    assert!(harness.live_value(KEY));
    assert_eq!(harness.history_len(KEY), 2);
    assert_eq!(harness.audits(AuditAction::Published), 1);

    let retry = harness
        .publish()
        .execute(Harness::publish_input())
        .await
        .unwrap();
    assert_eq!(retry.id(), publication.id());
    assert_eq!(harness.history_len(KEY), 2);
    assert_eq!(harness.audits(AuditAction::Published), 1);

    let draft = harness
        .rollback()
        .execute(RollbackInput {
            operation: "019a53a0-0000-7000-8000-000000000046".parse().unwrap(),
            actor: fixture::digest(),
            subject: format!("flag:{}", KEY.as_str()),
            historical_version: change::id::<VersionId>(2).to_string(),
        })
        .await
        .unwrap();
    assert_eq!(
        draft.current().unwrap().value(),
        ChangeValue::Boolean(false)
    );
    assert_eq!(harness.history_len(KEY), 2, "history must be preserved");
    assert!(harness.live_value(KEY), "rollback only drafts");
    assert_eq!(harness.audits(AuditAction::RollbackCreated), 1);
}

#[tokio::test]
async fn failed_or_unknown_health_blocks_enablement() {
    for (delivered, passed, expected) in [
        (true, Some(false), ReadinessStatus::Failed),
        (true, None, ReadinessStatus::Unknown),
    ] {
        let harness = Harness::new();
        let evidence = CapabilityEvidence::new(delivered, passed);
        let status = harness.seed_reviewed(KEY, evidence);
        assert_eq!(status, expected);
        assert_eq!(
            CapabilityReadiness::evaluate(
                KEY,
                change::id(3),
                change::id(2),
                ImpactProvenance::new("p", "s", fixture::now()).unwrap(),
                evidence,
            )
            .enablement(),
            Enablement::Blocked
        );

        let error = harness
            .publish()
            .execute(Harness::publish_input())
            .await
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
        assert!(!harness.live_value(KEY));
        assert_eq!(harness.history_len(KEY), 1);
        assert_eq!(harness.audits(AuditAction::Published), 0);
        assert!(
            harness
                .store
                .try_read_committed()
                .unwrap()
                .publications
                .is_empty()
        );
    }
}

#[tokio::test]
async fn unbuilt_capability_cannot_be_enabled_by_flag() {
    for flag in launch_flags() {
        let key = flag.key();
        let harness = Harness::new();
        harness.seed_flag_and_draft(key);

        let preview = harness
            .preview()
            .execute(PreviewInput {
                actor: fixture::digest(),
                change: change::id::<ChangeId>(1).to_string(),
                revision: change::id::<RevisionId>(3).to_string(),
                evidence: PreviewEvidence::None,
            })
            .await
            .unwrap();
        assert_eq!(
            preview.report.readiness(),
            Some(ReadinessStatus::NotDelivered)
        );

        let error = harness
            .approve()
            .execute(ApproveInput {
                actor: fixture::digest(),
                change: change::id::<ChangeId>(1).to_string(),
                preview: preview.report.id().to_string(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
        harness.assert_rejected_without_effects(key);
    }
}

const PASS: CapabilityEvidence = CapabilityEvidence::new(true, Some(true));

#[tokio::test]
async fn service_chain_enables_flag_with_trusted_delivered_pass_evidence() {
    let h = Harness::new();
    h.seed_live_flag(KEY);
    h.controlled.set(KEY, PASS);
    let draft = h.save_enable_draft(KEY).await;
    let report = h.preview_report(&draft).await;
    assert_eq!(report.readiness(), Some(ReadinessStatus::Ready));
    let approval = h.approve_report(&draft, &report).await.unwrap();
    assert_eq!(h.audits(AuditAction::Approved), 1);
    assert!(!h.live_value(KEY), "approval alone never enables");

    let publication = h.publish_approval(&draft, &approval).await.unwrap();
    assert_eq!(publication.state(), PublicationState::Completed);
    assert!(h.live_value(KEY));
    assert_eq!(h.history_len(KEY), 2);
    assert_eq!(h.audits(AuditAction::Published), 1);
    assert_eq!(h.store.try_read_committed().unwrap().publications.len(), 1);

    let retry = h.publish_approval(&draft, &approval).await.unwrap();
    assert_eq!(retry.id(), publication.id());
    assert_eq!(h.history_len(KEY), 2);
    assert_eq!(h.audits(AuditAction::Published), 1);
    assert_eq!(h.store.try_read_committed().unwrap().publications.len(), 1);
}

#[tokio::test]
async fn production_registry_service_chain_refuses_all_six_capabilities() {
    for flag in launch_flags() {
        let key = flag.key();
        let h = Harness::production();
        h.seed_live_flag(key);
        let draft = h.save_enable_draft(key).await;
        let report = h.preview_report(&draft).await;
        assert_eq!(report.readiness(), Some(ReadinessStatus::NotDelivered));
        let error = h.approve_report(&draft, &report).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
        h.assert_rejected_without_effects(key);
    }
}

#[tokio::test]
async fn evidence_degrading_after_approval_blocks_publish_and_keeps_flag_off() {
    for (changed, label) in [
        (CapabilityEvidence::new(true, Some(false)), "failed"),
        (CapabilityEvidence::new(true, None), "unknown"),
        (CapabilityEvidence::new(false, None), "not delivered"),
    ] {
        let h = Harness::new();
        h.seed_live_flag(KEY);
        h.controlled.set(KEY, PASS);
        let draft = h.save_enable_draft(KEY).await;
        let report = h.preview_report(&draft).await;
        let approval = h.approve_report(&draft, &report).await.unwrap();

        h.controlled.set(KEY, changed);
        let error = h.publish_approval(&draft, &approval).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable, "{label}");
        h.assert_not_enabled(KEY);
    }
}

#[tokio::test]
async fn evidence_changed_between_preview_and_approve_cannot_be_approved() {
    let degraded = Harness::new();
    degraded.seed_live_flag(KEY);
    degraded.controlled.set(KEY, PASS);
    let draft = degraded.save_enable_draft(KEY).await;
    let report = degraded.preview_report(&draft).await;
    degraded
        .controlled
        .set(KEY, CapabilityEvidence::new(true, Some(false)));
    let error = degraded.approve_report(&draft, &report).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    degraded.assert_rejected_without_effects(KEY);

    let improved = Harness::new();
    improved.seed_live_flag(KEY);
    let draft = improved.save_enable_draft(KEY).await;
    let report = improved.preview_report(&draft).await;
    assert_eq!(report.readiness(), Some(ReadinessStatus::NotDelivered));
    improved.controlled.set(KEY, PASS);
    let error = improved.approve_report(&draft, &report).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    improved.assert_rejected_without_effects(KEY);
}

#[tokio::test]
async fn changed_semantic_evidence_provenance_invalidates_approval() {
    let h = Harness::new();
    h.seed_live_flag(KEY);
    h.controlled.set(KEY, PASS);
    let draft = h.save_enable_draft(KEY).await;
    let report = h.preview_report(&draft).await;
    let approval = h.approve_report(&draft, &report).await.unwrap();

    h.controlled
        .set_with_source(KEY, PASS, "rotated-capability-evidence");
    let error = h.publish_approval(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleRevision);
    h.assert_not_enabled(KEY);

    h.controlled.set(KEY, PASS);
    let published = h.publish_approval(&draft, &approval).await.unwrap();
    assert_eq!(published.state(), PublicationState::Completed);
}

#[tokio::test]
async fn stale_revision_or_baseline_after_approval_cannot_enable_flag() {
    let revised = Harness::new();
    revised.seed_live_flag(KEY);
    revised.controlled.set(KEY, PASS);
    let draft = revised.save_enable_draft(KEY).await;
    let report = revised.preview_report(&draft).await;
    let approval = revised.approve_report(&draft, &report).await.unwrap();
    SaveDraft {
        uow: &revised.uow,
        sessions: &revised.sessions,
        admins: &revised.admins,
        settings: &revised.settings,
        flags: &revised.flags,
        changes: &revised.changes,
        audit: &revised.audit,
        clock: &revised.clock,
        ids: &revised.ids,
    }
    .execute(SaveDraftInput {
        actor: fixture::digest(),
        change: Some(draft.id()),
        subject: ChangeSubject::Flag(KEY),
        value: ChangeValue::Boolean(true),
        reason: ReasonCode::DraftChange,
        expected_head: draft.head(),
        schedule: None,
    })
    .await
    .unwrap();
    let error = revised
        .publish_approval(&draft, &approval)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleRevision);
    revised.assert_not_enabled(KEY);

    let moved = Harness::new();
    moved.seed_live_flag(KEY);
    moved.controlled.set(KEY, PASS);
    let draft = moved.save_enable_draft(KEY).await;
    let report = moved.preview_report(&draft).await;
    let approval = moved.approve_report(&draft, &report).await.unwrap();
    let newer = FlagVersion::new(
        change::id(90),
        KEY,
        false,
        fixture::admin().id(),
        fixture::now(),
    );
    moved.store.seed(|state| {
        state.flags.insert(KEY, FlagRecord::new(newer.clone()));
        state.flag_history.get_mut(&KEY).unwrap().push(newer);
    });
    let error = moved.publish_approval(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleRevision);
    assert!(!moved.live_value(KEY));
    assert_eq!(moved.audits(AuditAction::Published), 0);
}

#[tokio::test]
async fn scheduled_flag_block_is_durable_and_retries_after_evidence_recovers() {
    let due = fixture::now() + time::Duration::days(200);
    let h = Harness::new();
    h.seed_live_flag(KEY);
    h.controlled.set(KEY, PASS);
    let draft = h.save_scheduled_draft(KEY).await;
    let report = h.preview_report(&draft).await;
    let approval = h.approve_report(&draft, &report).await.unwrap();
    let request = h.schedule_approval(&draft, &approval).await.unwrap();

    h.controlled
        .set(KEY, CapabilityEvidence::new(true, Some(false)));
    h.clock.set(due);
    let error = h.scheduled().execute(request.id()).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    h.assert_not_enabled(KEY);
    {
        let committed = h.store.try_read_committed().unwrap();
        let stored = committed.publications.values().next().unwrap();
        assert_eq!(stored.state(), PublicationState::Blocked);
        assert_eq!(
            stored.blocked_reason(),
            Some(PublicationBlockedReason::CapabilityNotDelivered)
        );
    }

    h.controlled.set(KEY, PASS);
    let completed = h.scheduled().execute(request.id()).await.unwrap();
    assert_eq!(completed.id(), request.id());
    assert_eq!(completed.state(), PublicationState::Completed);
    assert!(h.live_value(KEY));
    assert_eq!(h.history_len(KEY), 2);
    assert_eq!(h.audits(AuditAction::Published), 1);
}

#[tokio::test]
async fn scheduled_flag_enablement_assesses_current_evidence_when_scheduling_and_running() {
    let due = fixture::now() + time::Duration::days(200);

    let h = Harness::new();
    h.seed_live_flag(KEY);
    h.controlled.set(KEY, PASS);
    let draft = h.save_scheduled_draft(KEY).await;
    let report = h.preview_report(&draft).await;
    let approval = h.approve_report(&draft, &report).await.unwrap();
    let request = h.schedule_approval(&draft, &approval).await.unwrap();
    assert_eq!(request.state(), PublicationState::Pending);
    h.clock.set(due);
    let completed = h.scheduled().execute(request.id()).await.unwrap();
    assert_eq!(completed.state(), PublicationState::Completed);
    assert!(h.live_value(KEY));
    assert_eq!(h.history_len(KEY), 2);
    assert_eq!(h.audits(AuditAction::Published), 1);

    for changed in [
        CapabilityEvidence::new(true, Some(false)),
        CapabilityEvidence::new(true, None),
        CapabilityEvidence::new(false, None),
    ] {
        let h = Harness::new();
        h.seed_live_flag(KEY);
        h.controlled.set(KEY, PASS);
        let draft = h.save_scheduled_draft(KEY).await;
        let report = h.preview_report(&draft).await;
        let approval = h.approve_report(&draft, &report).await.unwrap();
        let request = h.schedule_approval(&draft, &approval).await.unwrap();
        h.controlled.set(KEY, changed);
        h.clock.set(due);
        let error = h.scheduled().execute(request.id()).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
        h.assert_not_enabled(KEY);
    }

    let h = Harness::new();
    h.seed_live_flag(KEY);
    h.controlled.set(KEY, PASS);
    let draft = h.save_scheduled_draft(KEY).await;
    let report = h.preview_report(&draft).await;
    let approval = h.approve_report(&draft, &report).await.unwrap();
    h.controlled
        .set(KEY, CapabilityEvidence::new(true, Some(false)));
    let error = h.schedule_approval(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    h.assert_not_enabled(KEY);
}
