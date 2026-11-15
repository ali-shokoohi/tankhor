//! Shared fake/real publication workflow persistence contract.

use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
        change_approval::{Approval, ApprovalEligibility},
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        flag::FlagKey,
        publication::{
            PublicationBlockedReason, PublicationCancellationReason, PublicationDecision,
            PublicationRequest, PublicationState,
        },
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::{
        audit_repository::{AuditFilter, AuditQuery, AuditRepository},
        change_repository::ChangeRepository,
        flag_repository::{FlagRepository, FlagVersion},
        publication_repository::{
            DuePublicationsQuery, ExpectedPublicationState, PublicationRepository,
        },
        settings_repository::{SettingVersion, SettingsRepository},
    },
};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    ids::{
        AdminId, ApprovalId, AuditId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId,
    },
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use std::str::FromStr;
use time::{OffsetDateTime, macros::datetime};

#[async_trait::async_trait]
pub trait PublicationRepositoryContractHarness: Send + Sync {
    type Uow: UnitOfWork;
    type Repository: PublicationRepository;
    type Changes: ChangeRepository;
    type Settings: SettingsRepository;
    type Flags: FlagRepository;
    type Audits: AuditRepository;

    fn uow(&self) -> &Self::Uow;
    fn repository(&self) -> &Self::Repository;
    fn changes(&self) -> &Self::Changes;
    fn settings(&self) -> &Self::Settings;
    fn flags(&self) -> &Self::Flags;
    fn audits(&self) -> &Self::Audits;
    async fn begin_foreign(&self) -> Result<TxHandle, DomainError>;
}

fn id<T: FromStr>(n: u16) -> T {
    format!("019a53a0-5100-7000-8000-{n:012x}")
        .parse()
        .ok()
        .unwrap()
}

pub fn publication_repository_contract_admins() -> Vec<AdminId> {
    [1, 2, 3, 4].into_iter().map(id).collect()
}

const CREATOR: u16 = 1;
const REVIEWER: u16 = 2;
const APPROVER: u16 = 3;
const SCHEDULER_TWO: u16 = 4;

fn admin(n: u16) -> AdminId {
    id(n)
}

fn active_admin(n: u16, epoch: u64) -> AdminState {
    AdminState::new(admin(n), Eligibility::Active, SecurityEpoch::new(epoch))
}

#[allow(clippy::too_many_arguments)]
async fn seed_approved_change<H: PublicationRepositoryContractHarness>(
    harness: &H,
    change_seq: u16,
    revision_seq: u16,
    preview_seq: u16,
    approval_seq: u16,
    subject: ChangeSubject,
    baseline_version: VersionId,
    value: ChangeValue,
    schedule: Option<ScheduledTime>,
    at: OffsetDateTime,
) -> (ChangeDraft, PreviewReport, Approval) {
    let change_id = id::<ChangeId>(change_seq);
    let draft = ChangeDraft::new(change_id, subject, baseline_version, admin(CREATOR))
        .append_revision(
            ChangeRevision::new(
                id::<RevisionId>(revision_seq),
                change_id,
                1,
                value,
                schedule,
                admin(CREATOR),
                at,
            ),
            None,
        )
        .unwrap();
    let preview = PreviewReport::new(
        id::<PreviewId>(preview_seq),
        &draft,
        admin(REVIEWER),
        ImpactProvenance::new("upload/v1", "upload-ledger", at).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored", 0)],
    )
    .unwrap();
    let approval = Approval::new(
        id::<ApprovalId>(approval_seq),
        admin(APPROVER),
        &preview,
        at,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .changes()
        .create_draft(&mut tx, draft.clone())
        .await
        .unwrap();
    harness
        .changes()
        .save_preview(&mut tx, preview.clone())
        .await
        .unwrap();
    harness
        .changes()
        .save_approval(&mut tx, approval.clone())
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();
    (draft, preview, approval)
}

#[allow(clippy::missing_panics_doc, clippy::too_many_lines)]
pub async fn worker_and_http_publish_commit_one_effect<H: PublicationRepositoryContractHarness>(
    harness: &H,
) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t1 = datetime!(2026-01-01 01:00 UTC);
    let baseline = id::<VersionId>(102);
    let s1 = ScheduledTime::authorized_execution(due_t1, "Asia/Tehran".to_owned());
    let (d1, p1, a1) = seed_approved_change(
        harness,
        10,
        11,
        12,
        13,
        ChangeSubject::Setting(SettingKey::BuyerTempPhotoDays),
        baseline,
        ChangeValue::Number(20),
        Some(s1.clone()),
        t0,
    )
    .await;
    let req1 = PublicationRequest::new_scheduled(
        id::<PublicationId>(201),
        &active_admin(CREATOR, 0),
        &d1,
        &a1,
        &p1,
        baseline,
        &s1,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let stored1 = harness
        .repository()
        .request_or_retry(&mut tx, req1.clone())
        .await
        .unwrap();
    assert_eq!(stored1, req1);

    // Exact same ID + payload returns existing record idempotently
    let replay1 = harness
        .repository()
        .request_or_retry(&mut tx, req1.clone())
        .await
        .unwrap();
    assert_eq!(replay1, req1);

    // Same ID with different payload (e.g. different scheduling_security_epoch) -> IdempotencyConflict
    let conflicting_payload = PublicationRequest::new_scheduled(
        req1.id(),
        &active_admin(CREATOR, 1),
        &d1,
        &a1,
        &p1,
        baseline,
        &s1,
        None,
    )
    .unwrap();
    assert_eq!(
        harness
            .repository()
            .request_or_retry(&mut tx, conflicting_payload)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::IdempotencyConflict
    );

    // The authorized schedule is payload identity too; a same-ID retry cannot move it.
    let conflicting_schedule = PublicationRequest::from_stored(
        req1.id(),
        req1.change_id(),
        req1.subject(),
        req1.revision_id(),
        req1.preview_id(),
        req1.approval_id(),
        req1.baseline_version_id(),
        datetime!(2026-01-01 02:00 UTC),
        req1.zone().to_owned(),
        req1.scheduling_admin_id(),
        req1.scheduling_security_epoch(),
        req1.approver_id(),
        req1.reschedules_publication_id(),
        req1.is_urgent(),
        PublicationState::Pending,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(
        harness
            .repository()
            .request_or_retry(&mut tx, conflicting_schedule)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::IdempotencyConflict
    );

    // Different PublicationId reusing the same ApprovalId -> IdempotencyConflict
    let duplicate_approval = PublicationRequest::new_scheduled(
        id::<PublicationId>(299),
        &active_admin(CREATOR, 0),
        &d1,
        &a1,
        &p1,
        baseline,
        &s1,
        None,
    )
    .unwrap();
    assert_eq!(
        harness
            .repository()
            .request_or_retry(&mut tx, duplicate_approval)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::IdempotencyConflict
    );

    // Lock draft head -> publication request -> subject, then finalize once with one audit
    let locked_draft = harness
        .changes()
        .draft(&mut tx, d1.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(locked_draft.head(), Some(req1.revision_id()));
    let locked_req = harness
        .repository()
        .lock(&mut tx, req1.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(locked_req.state(), PublicationState::Pending);
    let locked_settings = harness
        .settings()
        .lock(&mut tx, vec![SettingKey::BuyerTempPhotoDays])
        .await
        .unwrap();
    assert_eq!(locked_settings[0].version().version(), baseline);

    let v_next = id::<VersionId>(101);
    harness
        .settings()
        .append_version(
            &mut tx,
            SettingVersion::new(
                v_next,
                SettingKey::BuyerTempPhotoDays,
                SettingValue::Number(20),
                admin(CREATOR),
                due_t1,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    harness
        .settings()
        .set_live(
            &mut tx,
            SettingKey::BuyerTempPhotoDays,
            Some(baseline),
            v_next,
        )
        .await
        .unwrap();
    let completed1 = harness
        .repository()
        .complete(
            &mut tx,
            ExpectedPublicationState::from_request(&locked_req),
            v_next,
            due_t1,
        )
        .await
        .unwrap();
    assert_eq!(completed1.state(), PublicationState::Completed);
    assert_eq!(completed1.completed_version_id(), Some(v_next));
    assert_eq!(completed1.completed_at(), Some(due_t1));

    let audit_entry = AuditEntry::try_from(AuditInput {
        id: id::<AuditId>(701),
        event_key: id::<AuditId>(701),
        actor: Some(Actor::Admin(admin(CREATOR))),
        action: Some(AuditAction::Published),
        subject: Some(Subject::Publication(req1.id())),
        occurred_at: Some(due_t1),
        reason: Some(ReasonCode::ScheduledPublication),
        metadata: AuditMetadata::scheduled(admin(CREATOR), admin(APPROVER), due_t1, due_t1),
    })
    .unwrap();
    harness.audits().append(&mut tx, audit_entry).await.unwrap();
    harness.uow().commit(tx).await.unwrap();

    // Independent worker/HTTP retry with the same request returns the single committed result
    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let retry_completed = harness
        .repository()
        .request_or_retry(&mut tx, req1.clone())
        .await
        .unwrap();
    assert_eq!(retry_completed, completed1);
    let page = harness
        .audits()
        .search(
            &mut tx,
            AuditQuery::new(
                AuditFilter::new(
                    None,
                    Some(AuditAction::Published),
                    Some(Subject::Publication(req1.id())),
                    None,
                    None,
                )
                .unwrap(),
                None,
                10,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.entries.len(), 1);
    harness.uow().commit(tx).await.unwrap();
}

#[allow(clippy::missing_panics_doc, clippy::too_many_lines)]
pub async fn aba_live_version_invalidates_approval<H: PublicationRepositoryContractHarness>(
    harness: &H,
) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t1 = datetime!(2026-01-01 01:30 UTC);
    let v_30_initial = id::<VersionId>(110);
    let v_7_middle = id::<VersionId>(111);
    let v_30_aba = id::<VersionId>(112);

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .settings()
        .seed(
            &mut tx,
            vec![
                SettingVersion::new(
                    v_30_initial,
                    SettingKey::AccountRecoveryDays,
                    SettingValue::Number(30),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
            ],
        )
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();

    let s = ScheduledTime::authorized_execution(due_t1, "Asia/Tehran".to_owned());
    let (draft, preview, approval) = seed_approved_change(
        harness,
        40,
        41,
        42,
        43,
        ChangeSubject::Setting(SettingKey::AccountRecoveryDays),
        v_30_initial,
        ChangeValue::Number(14),
        Some(s.clone()),
        t0,
    )
    .await;
    let req = PublicationRequest::new_scheduled(
        id::<PublicationId>(240),
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &preview,
        v_30_initial,
        &s,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req.clone())
        .await
        .unwrap();

    // ABA transition on AccountRecoveryDays: 30 (v_30_initial) -> 14 (v_7_middle) -> 30 (v_30_aba)
    harness
        .settings()
        .append_version(
            &mut tx,
            SettingVersion::new(
                v_7_middle,
                SettingKey::AccountRecoveryDays,
                SettingValue::Number(14),
                admin(CREATOR),
                datetime!(2026-01-01 00:15 UTC),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    harness
        .settings()
        .set_live(
            &mut tx,
            SettingKey::AccountRecoveryDays,
            Some(v_30_initial),
            v_7_middle,
        )
        .await
        .unwrap();
    harness
        .settings()
        .append_version(
            &mut tx,
            SettingVersion::new(
                v_30_aba,
                SettingKey::AccountRecoveryDays,
                SettingValue::Number(30),
                admin(CREATOR),
                datetime!(2026-01-01 00:30 UTC),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    harness
        .settings()
        .set_live(
            &mut tx,
            SettingKey::AccountRecoveryDays,
            Some(v_7_middle),
            v_30_aba,
        )
        .await
        .unwrap();

    let live = harness
        .settings()
        .get(&mut tx, SettingKey::AccountRecoveryDays)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(live.version().value(), &SettingValue::Number(30));
    assert_eq!(live.version().version(), v_30_aba);

    let decision = req.evaluate_execution(
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &preview,
        live.version().version(),
        due_t1,
    );
    assert_eq!(
        decision,
        PublicationDecision::Blocked(PublicationBlockedReason::StaleBaseline)
    );
    let blocked = harness
        .repository()
        .block(
            &mut tx,
            ExpectedPublicationState::from_request(&req),
            PublicationBlockedReason::StaleBaseline,
        )
        .await
        .unwrap();
    assert_eq!(blocked.state(), PublicationState::Blocked);
    assert_eq!(
        blocked.blocked_reason(),
        Some(PublicationBlockedReason::StaleBaseline)
    );
    harness.uow().commit(tx).await.unwrap();
}

#[allow(clippy::missing_panics_doc, clippy::too_many_lines)]
pub async fn unrelated_subject_change_preserves_approval<
    H: PublicationRepositoryContractHarness,
>(
    harness: &H,
) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t1 = datetime!(2026-01-01 02:00 UTC);
    let v_timeout_base = id::<VersionId>(120);
    let v_flag_base = id::<VersionId>(121);
    let v_flag_next = id::<VersionId>(122);

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .settings()
        .seed(
            &mut tx,
            vec![
                SettingVersion::new(
                    v_timeout_base,
                    SettingKey::StudioMaxCards,
                    SettingValue::Number(30),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
            ],
        )
        .await
        .unwrap();
    harness
        .flags()
        .seed(
            &mut tx,
            vec![FlagVersion::new(
                v_flag_base,
                FlagKey::PartnerWidgetApi,
                false,
                admin(CREATOR),
                datetime!(2025-01-01 00:00 UTC),
            )],
        )
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();

    let s = ScheduledTime::authorized_execution(due_t1, "Asia/Tehran".to_owned());
    let (draft, preview, approval) = seed_approved_change(
        harness,
        50,
        51,
        52,
        53,
        ChangeSubject::Setting(SettingKey::StudioMaxCards),
        v_timeout_base,
        ChangeValue::Number(45),
        Some(s.clone()),
        t0,
    )
    .await;
    let req = PublicationRequest::new_scheduled(
        id::<PublicationId>(250),
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &preview,
        v_timeout_base,
        &s,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req.clone())
        .await
        .unwrap();

    // Mutate an unrelated subject (FlagKey::PartnerWidgetApi)
    harness
        .flags()
        .append_version(
            &mut tx,
            FlagVersion::new(
                v_flag_next,
                FlagKey::PartnerWidgetApi,
                false,
                admin(CREATOR),
                datetime!(2026-01-01 01:00 UTC),
            ),
        )
        .await
        .unwrap();
    harness
        .flags()
        .set_live(
            &mut tx,
            FlagKey::PartnerWidgetApi,
            Some(v_flag_base),
            v_flag_next,
        )
        .await
        .unwrap();

    let target_live = harness
        .settings()
        .get(&mut tx, SettingKey::StudioMaxCards)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(target_live.version().version(), v_timeout_base);
    assert_eq!(
        approval.eligibility(&preview),
        ApprovalEligibility::Eligible
    );
    assert_eq!(
        req.evaluate_execution(
            &active_admin(CREATOR, 0),
            &draft,
            &approval,
            &preview,
            target_live.version().version(),
            due_t1,
        ),
        PublicationDecision::ReadyToPublish {
            value: ChangeValue::Number(45),
            scheduled_at: due_t1,
            executed_at: due_t1,
        }
    );
    harness.uow().commit(tx).await.unwrap();
}

#[allow(clippy::missing_panics_doc, clippy::too_many_lines)]
pub async fn stale_publication_state_rejects_stale_worker<
    H: PublicationRepositoryContractHarness,
>(
    harness: &H,
) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t1 = datetime!(2026-01-01 02:30 UTC);
    let live_timeout = {
        let mut tx = harness
            .uow()
            .begin(TransactionMode::ReadOnly)
            .await
            .unwrap();
        let v = harness
            .settings()
            .get(&mut tx, SettingKey::StudioAutoDraftDays)
            .await
            .unwrap()
            .unwrap()
            .version()
            .version();
        harness.uow().commit(tx).await.unwrap();
        v
    };

    let s = ScheduledTime::authorized_execution(due_t1, "Asia/Tehran".to_owned());
    let (draft, preview, approval) = seed_approved_change(
        harness,
        60,
        61,
        62,
        63,
        ChangeSubject::Setting(SettingKey::StudioAutoDraftDays),
        live_timeout,
        ChangeValue::Number(60),
        Some(s.clone()),
        t0,
    )
    .await;
    let req = PublicationRequest::new_scheduled(
        id::<PublicationId>(260),
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &preview,
        live_timeout,
        &s,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req.clone())
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();

    // Precommit failure / rollback leaves pending work durable
    let mut crash_tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let v_aborted = id::<VersionId>(161);
    harness
        .settings()
        .append_version(
            &mut crash_tx,
            SettingVersion::new(
                v_aborted,
                SettingKey::StudioMaxCards,
                SettingValue::Number(60),
                admin(CREATOR),
                due_t1,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    harness
        .repository()
        .complete(
            &mut crash_tx,
            ExpectedPublicationState::from_request(&req),
            v_aborted,
            due_t1,
        )
        .await
        .unwrap();
    harness.uow().rollback(crash_tx).await.unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let still_pending = harness
        .repository()
        .get(&mut tx, req.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(still_pending.state(), PublicationState::Pending);

    // Block the request, then prove a stale worker expecting Pending is rejected
    let blocked = harness
        .repository()
        .block(
            &mut tx,
            ExpectedPublicationState::from_request(&req),
            PublicationBlockedReason::InvalidatedApproval,
        )
        .await
        .unwrap();
    assert_eq!(blocked.state(), PublicationState::Blocked);

    let v_stale = id::<VersionId>(162);
    harness
        .settings()
        .append_version(
            &mut tx,
            SettingVersion::new(
                v_stale,
                SettingKey::StudioMaxCards,
                SettingValue::Number(60),
                admin(CREATOR),
                due_t1,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        harness
            .repository()
            .complete(
                &mut tx,
                ExpectedPublicationState::from_request(&req),
                v_stale,
                due_t1,
            )
            .await
            .unwrap_err()
            .code(),
        ErrorCode::StaleRevision
    );
    harness.uow().commit(tx).await.unwrap();
}

#[allow(clippy::missing_panics_doc, clippy::too_many_lines)]
pub async fn unknown_prerequisite_persists_blocked_reason<
    H: PublicationRepositoryContractHarness,
>(
    harness: &H,
) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t1 = datetime!(2026-01-01 03:00 UTC);
    let live_timeout = {
        let mut tx = harness
            .uow()
            .begin(TransactionMode::ReadOnly)
            .await
            .unwrap();
        let v = harness
            .settings()
            .get(&mut tx, SettingKey::StudioTempUploadDays)
            .await
            .unwrap()
            .unwrap()
            .version()
            .version();
        harness.uow().commit(tx).await.unwrap();
        v
    };

    let s = ScheduledTime::authorized_execution(due_t1, "Asia/Tehran".to_owned());
    let (draft, preview, approval) = seed_approved_change(
        harness,
        70,
        71,
        72,
        73,
        ChangeSubject::Setting(SettingKey::StudioTempUploadDays),
        live_timeout,
        ChangeValue::Number(50),
        Some(s.clone()),
        t0,
    )
    .await;
    let req = PublicationRequest::new_scheduled(
        id::<PublicationId>(270),
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &preview,
        live_timeout,
        &s,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req.clone())
        .await
        .unwrap();

    let unknown_report = PreviewReport::new(
        id::<PreviewId>(74),
        &draft,
        admin(REVIEWER),
        ImpactProvenance::new("upload/v1", "upload-ledger", due_t1).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::unavailable("stored")],
    )
    .unwrap();
    let decision = req.evaluate_execution(
        &active_admin(CREATOR, 0),
        &draft,
        &approval,
        &unknown_report,
        live_timeout,
        due_t1,
    );
    assert_eq!(
        decision,
        PublicationDecision::Blocked(PublicationBlockedReason::EvidenceUnavailable)
    );

    let blocked = harness
        .repository()
        .block(
            &mut tx,
            ExpectedPublicationState::from_request(&req),
            PublicationBlockedReason::EvidenceUnavailable,
        )
        .await
        .unwrap();
    assert_eq!(blocked.state(), PublicationState::Blocked);
    assert_eq!(
        blocked.blocked_reason(),
        Some(PublicationBlockedReason::EvidenceUnavailable)
    );
    harness.uow().commit(tx).await.unwrap();

    // Retryable blocked request remains in due_candidates and can be reopened by request_or_retry
    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let due = harness
        .repository()
        .due_candidates(&mut tx, DuePublicationsQuery::new(due_t1, 20).unwrap())
        .await
        .unwrap();
    assert!(due.iter().any(|item| item.id() == req.id()));

    let reopened = harness
        .repository()
        .request_or_retry(&mut tx, req.clone())
        .await
        .unwrap();
    assert_eq!(reopened.state(), PublicationState::Pending);
    assert_eq!(reopened.blocked_reason(), None);
    harness.uow().commit(tx).await.unwrap();
}

#[allow(clippy::missing_panics_doc)]
pub async fn overdue_effect_is_not_backdated<H: PublicationRepositoryContractHarness>(harness: &H) {
    let scheduled_t = datetime!(2026-01-01 03:00 UTC);
    let actual_overdue_t = datetime!(2026-01-01 04:15 UTC);
    let req_id = id::<PublicationId>(270);

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let locked = harness
        .repository()
        .lock(&mut tx, req_id)
        .await
        .unwrap()
        .unwrap();
    let v_overdue = id::<VersionId>(171);
    harness
        .settings()
        .append_version(
            &mut tx,
            SettingVersion::new(
                v_overdue,
                SettingKey::StudioTempUploadDays,
                SettingValue::Number(50),
                admin(CREATOR),
                actual_overdue_t,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    harness
        .settings()
        .set_live(
            &mut tx,
            SettingKey::StudioTempUploadDays,
            Some(locked.baseline_version_id()),
            v_overdue,
        )
        .await
        .unwrap();
    let completed = harness
        .repository()
        .complete(
            &mut tx,
            ExpectedPublicationState::from_request(&locked),
            v_overdue,
            actual_overdue_t,
        )
        .await
        .unwrap();
    assert_eq!(completed.scheduled_at(), scheduled_t);
    assert_eq!(completed.completed_at(), Some(actual_overdue_t));
    assert_ne!(completed.completed_at(), Some(completed.scheduled_at()));
    harness.uow().commit(tx).await.unwrap();
}

/// # Panics
/// Panics if the repository or unit-of-work violates the shared contract.
#[allow(clippy::too_many_lines)]
pub async fn publication_repository_contract<H: PublicationRepositoryContractHarness>(harness: &H) {
    let t0 = datetime!(2026-01-01 00:00 UTC);
    let due_t2 = datetime!(2026-01-01 02:00 UTC);
    let future_t3 = datetime!(2026-01-01 05:00 UTC);
    let baseline = id::<VersionId>(100);

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .settings()
        .seed(
            &mut tx,
            vec![
                SettingVersion::new(
                    baseline,
                    SettingKey::UploadMaxMb,
                    SettingValue::Number(15),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(102),
                    SettingKey::BuyerTempPhotoDays,
                    SettingValue::Number(7),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(103),
                    SettingKey::StudioTempUploadDays,
                    SettingValue::Number(30),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(104),
                    SettingKey::StudioAutoDraftDays,
                    SettingValue::Number(1),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(105),
                    SettingKey::BuyerMaxPermanentPhotos,
                    SettingValue::Number(5),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(106),
                    SettingKey::UploadMinShortestEdgePx,
                    SettingValue::Number(512),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
                SettingVersion::new(
                    id::<VersionId>(107),
                    SettingKey::GenerationMaxAttempts,
                    SettingValue::Number(3),
                    admin(CREATOR),
                    datetime!(2025-01-01 00:00 UTC),
                )
                .unwrap(),
            ],
        )
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();

    let s_ro = ScheduledTime::authorized_execution(due_t2, "Asia/Tehran".to_owned());
    let (d_ro, p_ro, a_ro) = seed_approved_change(
        harness,
        1,
        2,
        3,
        4,
        ChangeSubject::Setting(SettingKey::BuyerMaxPermanentPhotos),
        id::<VersionId>(105),
        ChangeValue::Number(8),
        Some(s_ro.clone()),
        t0,
    )
    .await;
    let req_ro = PublicationRequest::new_scheduled(
        id::<PublicationId>(200),
        &active_admin(CREATOR, 0),
        &d_ro,
        &a_ro,
        &p_ro,
        id::<VersionId>(105),
        &s_ro,
        None,
    )
    .unwrap();

    // Read-only / foreign transaction rejection
    let mut ro_tx = harness
        .uow()
        .begin(TransactionMode::ReadOnly)
        .await
        .unwrap();
    assert_eq!(
        harness
            .repository()
            .request_or_retry(&mut ro_tx, req_ro.clone())
            .await
            .unwrap_err()
            .category(),
        ErrorCategory::InvalidHandle
    );
    harness.uow().rollback(ro_tx).await.unwrap();

    let mut foreign_tx = harness.begin_foreign().await.unwrap();
    assert_eq!(
        harness
            .repository()
            .get(&mut foreign_tx, req_ro.id())
            .await
            .unwrap_err()
            .category(),
        ErrorCategory::InvalidHandle
    );

    // Run all named T370 sub-cases
    worker_and_http_publish_commit_one_effect(harness).await;
    aba_live_version_invalidates_approval(harness).await;
    unrelated_subject_change_preserves_approval(harness).await;
    stale_publication_state_rejects_stale_worker(harness).await;
    unknown_prerequisite_persists_blocked_reason(harness).await;
    overdue_effect_is_not_backdated(harness).await;

    // Terminal cancellation, audit rollback, due exclusion, and linked rescheduling
    let s2 = ScheduledTime::authorized_execution(due_t2, "Asia/Tehran".to_owned());
    let (d2, p2, a2) = seed_approved_change(
        harness,
        20,
        21,
        22,
        23,
        ChangeSubject::Setting(SettingKey::UploadMinShortestEdgePx),
        id::<VersionId>(106),
        ChangeValue::Number(600),
        Some(s2.clone()),
        t0,
    )
    .await;
    let req2 = PublicationRequest::new_scheduled(
        id::<PublicationId>(202),
        &active_admin(CREATOR, 0),
        &d2,
        &a2,
        &p2,
        id::<VersionId>(106),
        &s2,
        None,
    )
    .unwrap();

    let s3 = ScheduledTime::authorized_execution(future_t3, "Asia/Tehran".to_owned());
    let (d3, p3, a3) = seed_approved_change(
        harness,
        30,
        31,
        32,
        33,
        ChangeSubject::Setting(SettingKey::GenerationMaxAttempts),
        id::<VersionId>(107),
        ChangeValue::Number(3),
        Some(s3.clone()),
        t0,
    )
    .await;
    let req3_future = PublicationRequest::new_scheduled(
        id::<PublicationId>(203),
        &active_admin(CREATOR, 0),
        &d3,
        &a3,
        &p3,
        id::<VersionId>(107),
        &s3,
        None,
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req2.clone())
        .await
        .unwrap();
    harness
        .repository()
        .request_or_retry(&mut tx, req3_future.clone())
        .await
        .unwrap();
    harness.uow().commit(tx).await.unwrap();

    // If cancellation audit rolls back, cancellation does not commit
    let mut rolled_back_cancel = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .repository()
        .cancel(
            &mut rolled_back_cancel,
            ExpectedPublicationState::from_request(&req2),
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            due_t2,
        )
        .await
        .unwrap();
    harness.uow().rollback(rolled_back_cancel).await.unwrap();

    // Committed terminal cancellation + audit
    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let cancelled2 = harness
        .repository()
        .cancel(
            &mut tx,
            ExpectedPublicationState::from_request(&req2),
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            due_t2,
        )
        .await
        .unwrap();
    assert_eq!(cancelled2.state(), PublicationState::Cancelled);
    assert_eq!(
        cancelled2.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminEpochChanged)
    );
    assert_eq!(cancelled2.cancelled_at(), Some(due_t2));

    let cancel_audit = AuditEntry::try_from(AuditInput {
        id: id::<AuditId>(702),
        event_key: id::<AuditId>(702),
        actor: Some(Actor::Admin(admin(CREATOR))),
        action: Some(AuditAction::ScheduledCancelled),
        subject: Some(Subject::Publication(req2.id())),
        occurred_at: Some(due_t2),
        reason: Some(ReasonCode::AdminRevoked),
        metadata: AuditMetadata::scheduled(admin(CREATOR), admin(APPROVER), due_t2, due_t2),
    })
    .unwrap();
    harness
        .audits()
        .append(&mut tx, cancel_audit)
        .await
        .unwrap();

    // Terminal cancelled request cannot be completed or blocked, and request_or_retry returns cancelled without reopening
    assert_eq!(
        harness
            .repository()
            .complete(
                &mut tx,
                ExpectedPublicationState::from_request(&req2),
                id::<VersionId>(101),
                due_t2,
            )
            .await
            .unwrap_err()
            .code(),
        ErrorCode::StaleRevision
    );
    assert_eq!(
        harness
            .repository()
            .block(
                &mut tx,
                ExpectedPublicationState::from_request(&req2),
                PublicationBlockedReason::InvalidatedApproval,
            )
            .await
            .unwrap_err()
            .code(),
        ErrorCode::StaleRevision
    );
    let cancelled_replay = harness
        .repository()
        .request_or_retry(&mut tx, req2.clone())
        .await
        .unwrap();
    assert_eq!(cancelled_replay, cancelled2);
    harness.uow().commit(tx).await.unwrap();

    // Cancelled req2 is excluded from due_candidates
    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadOnly)
        .await
        .unwrap();
    let due_after = harness
        .repository()
        .due_candidates(&mut tx, DuePublicationsQuery::new(due_t2, 10).unwrap())
        .await
        .unwrap();
    assert!(!due_after.iter().any(|item| item.id() == req2.id()));
    harness.uow().commit(tx).await.unwrap();

    // Rescheduling linkage by a different admin
    let p2_resched = PreviewReport::new(
        id::<PreviewId>(24),
        &d2,
        admin(REVIEWER),
        ImpactProvenance::new("upload/v1", "upload-ledger", due_t2).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored", 0)],
    )
    .unwrap();
    let a2_resched =
        Approval::new(id::<ApprovalId>(25), admin(APPROVER), &p2_resched, due_t2).unwrap();
    let req2_rescheduled = PublicationRequest::new_scheduled(
        id::<PublicationId>(204),
        &active_admin(SCHEDULER_TWO, 0),
        &d2,
        &a2_resched,
        &p2_resched,
        id::<VersionId>(106),
        &s2,
        Some(&cancelled2),
    )
    .unwrap();

    let mut tx = harness
        .uow()
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    harness
        .changes()
        .save_preview(&mut tx, p2_resched)
        .await
        .unwrap();
    harness
        .changes()
        .save_approval(&mut tx, a2_resched)
        .await
        .unwrap();
    let stored_resched = harness
        .repository()
        .request_or_retry(&mut tx, req2_rescheduled.clone())
        .await
        .unwrap();
    assert_eq!(stored_resched.reschedules_publication_id(), Some(req2.id()));
    assert_eq!(stored_resched.scheduling_admin_id(), admin(SCHEDULER_TWO));

    let locked = harness
        .repository()
        .lock(&mut tx, req2_rescheduled.id())
        .await
        .unwrap();
    assert_eq!(locked, Some(stored_resched));

    let history_for_d2 = harness
        .repository()
        .for_change(&mut tx, d2.id())
        .await
        .unwrap();
    assert_eq!(history_for_d2.len(), 2);
    assert_eq!(history_for_d2[0].id(), req2.id());
    assert_eq!(history_for_d2[1].id(), req2_rescheduled.id());

    // Flag readiness check on undelivered flag remained OFF
    harness.uow().commit(tx).await.unwrap();
}
