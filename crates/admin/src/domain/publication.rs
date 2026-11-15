//! Pure publication state machine, exact review/baseline/ABA identity, and scheduler epoch checks.

use crate::domain::{
    admin_state::{AdminState, Eligibility, SecurityEpoch},
    change_approval::{Approval, ApprovalEligibility},
    change_preview::PreviewReport,
    change_revision::{ChangeDraft, ChangeSubject, ChangeValue},
    flag_readiness::ReadinessStatus,
    scheduled_time::ScheduledTime,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublicationState {
    Pending,
    Blocked,
    Cancelled,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublicationBlockedReason {
    InvalidatedApproval,
    StaleBaseline,
    EvidenceUnavailable,
    CapabilityNotDelivered,
    PrerequisiteUnavailable,
}

impl PublicationBlockedReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidatedApproval => "invalidated_approval",
            Self::StaleBaseline => "stale_baseline",
            Self::EvidenceUnavailable => "evidence_unavailable",
            Self::CapabilityNotDelivered => "capability_not_delivered",
            Self::PrerequisiteUnavailable => "prerequisite_unavailable",
        }
    }

    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::InvalidatedApproval => "console-publication-blocked-invalidated-approval",
            Self::StaleBaseline => "console-publication-blocked-stale-baseline",
            Self::EvidenceUnavailable => "console-publication-blocked-evidence-unavailable",
            Self::CapabilityNotDelivered => "console-publication-blocked-capability-not-delivered",
            Self::PrerequisiteUnavailable => "console-publication-blocked-prerequisite-unavailable",
        }
    }
}

impl std::str::FromStr for PublicationBlockedReason {
    type Err = DomainError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "invalidated_approval" => Ok(Self::InvalidatedApproval),
            "stale_baseline" => Ok(Self::StaleBaseline),
            "evidence_unavailable" => Ok(Self::EvidenceUnavailable),
            "capability_not_delivered" => Ok(Self::CapabilityNotDelivered),
            "prerequisite_unavailable" => Ok(Self::PrerequisiteUnavailable),
            _ => Err(DomainError::validation(
                kernel::error::ErrorCode::InvalidValue,
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublicationCancellationReason {
    SchedulingAdminRevoked,
    SchedulingAdminDeactivated,
    SchedulingAdminEpochChanged,
}

impl PublicationCancellationReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SchedulingAdminRevoked => "scheduling_admin_revoked",
            Self::SchedulingAdminDeactivated => "scheduling_admin_deactivated",
            Self::SchedulingAdminEpochChanged => "scheduling_admin_epoch_changed",
        }
    }

    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::SchedulingAdminRevoked => "console-publication-cancelled-admin-revoked",
            Self::SchedulingAdminDeactivated => "console-publication-cancelled-admin-deactivated",
            Self::SchedulingAdminEpochChanged => "console-publication-cancelled-epoch-changed",
        }
    }
}

impl std::str::FromStr for PublicationCancellationReason {
    type Err = DomainError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "scheduling_admin_revoked" => Ok(Self::SchedulingAdminRevoked),
            "scheduling_admin_deactivated" => Ok(Self::SchedulingAdminDeactivated),
            "scheduling_admin_epoch_changed" => Ok(Self::SchedulingAdminEpochChanged),
            _ => Err(DomainError::validation(
                kernel::error::ErrorCode::InvalidValue,
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationDecision {
    ReadyToPublish {
        value: ChangeValue,
        scheduled_at: OffsetDateTime,
        executed_at: OffsetDateTime,
    },
    NotYetDue {
        scheduled_at: OffsetDateTime,
    },
    Blocked(PublicationBlockedReason),
    Cancelled(PublicationCancellationReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationRequest {
    id: PublicationId,
    change_id: ChangeId,
    subject: ChangeSubject,
    revision_id: RevisionId,
    preview_id: PreviewId,
    approval_id: ApprovalId,
    baseline_version_id: VersionId,
    scheduled_at: OffsetDateTime,
    zone: String,
    scheduling_admin_id: AdminId,
    scheduling_security_epoch: SecurityEpoch,
    approver_id: AdminId,
    reschedules_publication_id: Option<PublicationId>,
    urgent: bool,
    state: PublicationState,
    blocked_reason: Option<PublicationBlockedReason>,
    cancellation_reason: Option<PublicationCancellationReason>,
    cancelled_at: Option<OffsetDateTime>,
    completed_version_id: Option<VersionId>,
    completed_at: Option<OffsetDateTime>,
}

impl PublicationRequest {
    /// Rehydrates a stored publication request from durable persistence.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub const fn from_stored(
        id: PublicationId,
        change_id: ChangeId,
        subject: ChangeSubject,
        revision_id: RevisionId,
        preview_id: PreviewId,
        approval_id: ApprovalId,
        baseline_version_id: VersionId,
        scheduled_at: OffsetDateTime,
        zone: String,
        scheduling_admin_id: AdminId,
        scheduling_security_epoch: SecurityEpoch,
        approver_id: AdminId,
        reschedules_publication_id: Option<PublicationId>,
        urgent: bool,
        state: PublicationState,
        blocked_reason: Option<PublicationBlockedReason>,
        cancellation_reason: Option<PublicationCancellationReason>,
        cancelled_at: Option<OffsetDateTime>,
        completed_version_id: Option<VersionId>,
        completed_at: Option<OffsetDateTime>,
    ) -> Self {
        Self {
            id,
            change_id,
            subject,
            revision_id,
            preview_id,
            approval_id,
            baseline_version_id,
            scheduled_at,
            zone,
            scheduling_admin_id,
            scheduling_security_epoch,
            approver_id,
            reschedules_publication_id,
            urgent,
            state,
            blocked_reason,
            cancellation_reason,
            cancelled_at,
            completed_version_id,
            completed_at,
        }
    }

    /// # Errors
    /// Rejects unauthorized actors, mismatched draft/preview/approval identities, or invalid reschedules.
    #[allow(clippy::too_many_arguments)]
    pub fn new_immediate(
        id: PublicationId,
        scheduler: &AdminState,
        draft: &ChangeDraft,
        approval: &Approval,
        current_report: &PreviewReport,
        live_baseline_version: VersionId,
        now: OffsetDateTime,
        urgent: bool,
    ) -> Result<Self, DomainError> {
        let schedule = ScheduledTime::authorized_execution(now, "Asia/Tehran".to_owned());
        Self::create_verified(
            id,
            scheduler,
            draft,
            approval,
            current_report,
            live_baseline_version,
            &schedule,
            None,
            urgent,
        )
    }

    /// # Errors
    /// Rejects unauthorized actors, mismatched draft/preview/approval identities, or invalid reschedules.
    #[allow(clippy::too_many_arguments)]
    pub fn new_scheduled(
        id: PublicationId,
        scheduler: &AdminState,
        draft: &ChangeDraft,
        approval: &Approval,
        current_report: &PreviewReport,
        live_baseline_version: VersionId,
        schedule: &ScheduledTime,
        reschedules: Option<&Self>,
    ) -> Result<Self, DomainError> {
        Self::create_verified(
            id,
            scheduler,
            draft,
            approval,
            current_report,
            live_baseline_version,
            schedule,
            reschedules,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_verified(
        id: PublicationId,
        scheduler: &AdminState,
        draft: &ChangeDraft,
        approval: &Approval,
        current_report: &PreviewReport,
        live_baseline_version: VersionId,
        schedule: &ScheduledTime,
        reschedules: Option<&Self>,
        urgent: bool,
    ) -> Result<Self, DomainError> {
        if !scheduler.is_eligible() {
            return Err(DomainError::forbidden(ErrorCode::PermissionDenied));
        }

        if let Some(prev) = reschedules {
            if prev.state != PublicationState::Cancelled || prev.id == id {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            if prev.scheduling_admin_id == scheduler.id() {
                return Err(DomainError::forbidden(ErrorCode::PermissionDenied));
            }
            if prev.subject != draft.subject() {
                return Err(DomainError::validation(ErrorCode::InvalidValue));
            }
        }

        let Some(head_rev) = draft.current() else {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        };

        let reviewed = approval.approved_report();
        if reviewed.change_id() != draft.id()
            || reviewed.revision_id() != head_rev.id()
            || reviewed.subject() != draft.subject()
        {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        if !urgent && head_rev.scheduled_at() != Some(schedule) {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        if draft.baseline_version() != live_baseline_version
            || reviewed.baseline_version() != live_baseline_version
            || current_report.baseline_version() != live_baseline_version
        {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        match approval.eligibility(current_report) {
            ApprovalEligibility::Eligible => {}
            ApprovalEligibility::RequiresReapproval => {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            ApprovalEligibility::EvidenceUnavailable => {
                return Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable));
            }
        }

        if let ChangeSubject::Flag(_flag) = draft.subject()
            && head_rev.value() == ChangeValue::Boolean(true)
            && current_report.readiness() != Some(ReadinessStatus::Ready)
        {
            return Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable));
        }

        Ok(Self {
            id,
            change_id: draft.id(),
            subject: draft.subject(),
            revision_id: head_rev.id(),
            preview_id: reviewed.id(),
            approval_id: approval.id(),
            baseline_version_id: live_baseline_version,
            scheduled_at: schedule.utc(),
            zone: schedule.zone().to_owned(),
            scheduling_admin_id: scheduler.id(),
            scheduling_security_epoch: scheduler.epoch(),
            approver_id: approval.approver_id(),
            reschedules_publication_id: reschedules.map(Self::id),
            urgent,
            state: PublicationState::Pending,
            blocked_reason: None,
            cancellation_reason: None,
            cancelled_at: None,
            completed_version_id: None,
            completed_at: None,
        })
    }

    #[must_use]
    pub const fn id(&self) -> PublicationId {
        self.id
    }

    #[must_use]
    pub const fn change_id(&self) -> ChangeId {
        self.change_id
    }

    #[must_use]
    pub const fn subject(&self) -> ChangeSubject {
        self.subject
    }

    #[must_use]
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }

    #[must_use]
    pub const fn preview_id(&self) -> PreviewId {
        self.preview_id
    }

    #[must_use]
    pub const fn approval_id(&self) -> ApprovalId {
        self.approval_id
    }

    #[must_use]
    pub const fn baseline_version_id(&self) -> VersionId {
        self.baseline_version_id
    }

    #[must_use]
    pub const fn scheduled_at(&self) -> OffsetDateTime {
        self.scheduled_at
    }

    #[must_use]
    pub fn zone(&self) -> &str {
        &self.zone
    }

    #[must_use]
    pub const fn scheduling_admin_id(&self) -> AdminId {
        self.scheduling_admin_id
    }

    #[must_use]
    pub const fn scheduling_security_epoch(&self) -> SecurityEpoch {
        self.scheduling_security_epoch
    }

    #[must_use]
    pub const fn approver_id(&self) -> AdminId {
        self.approver_id
    }

    #[must_use]
    pub const fn reschedules_publication_id(&self) -> Option<PublicationId> {
        self.reschedules_publication_id
    }

    #[must_use]
    pub const fn is_urgent(&self) -> bool {
        self.urgent
    }

    #[must_use]
    pub const fn state(&self) -> PublicationState {
        self.state
    }

    #[must_use]
    pub const fn blocked_reason(&self) -> Option<PublicationBlockedReason> {
        self.blocked_reason
    }

    #[must_use]
    pub const fn cancellation_reason(&self) -> Option<PublicationCancellationReason> {
        self.cancellation_reason
    }

    #[must_use]
    pub const fn cancelled_at(&self) -> Option<OffsetDateTime> {
        self.cancelled_at
    }

    #[must_use]
    pub const fn completed_version_id(&self) -> Option<VersionId> {
        self.completed_version_id
    }

    #[must_use]
    pub const fn completed_at(&self) -> Option<OffsetDateTime> {
        self.completed_at
    }

    #[must_use]
    pub fn evaluate_execution(
        &self,
        scheduler: &AdminState,
        draft: &ChangeDraft,
        approval: &Approval,
        current_report: &PreviewReport,
        live_baseline_version: VersionId,
        now: OffsetDateTime,
    ) -> PublicationDecision {
        if self.state == PublicationState::Cancelled {
            return PublicationDecision::Cancelled(
                self.cancellation_reason
                    .unwrap_or(PublicationCancellationReason::SchedulingAdminEpochChanged),
            );
        }

        if scheduler.id() != self.scheduling_admin_id {
            return PublicationDecision::Blocked(PublicationBlockedReason::PrerequisiteUnavailable);
        }

        // 1. Confirmed invalid scheduling authority takes precedence over unavailable evidence or approval checks.
        match scheduler.eligibility() {
            Eligibility::Revoked => {
                return PublicationDecision::Cancelled(
                    PublicationCancellationReason::SchedulingAdminRevoked,
                );
            }
            Eligibility::Deactivated => {
                return PublicationDecision::Cancelled(
                    PublicationCancellationReason::SchedulingAdminDeactivated,
                );
            }
            Eligibility::Recovering | Eligibility::Invited => {
                return PublicationDecision::Cancelled(
                    PublicationCancellationReason::SchedulingAdminEpochChanged,
                );
            }
            Eligibility::Active => {
                if scheduler.epoch() != self.scheduling_security_epoch {
                    return PublicationDecision::Cancelled(
                        PublicationCancellationReason::SchedulingAdminEpochChanged,
                    );
                }
            }
        }

        // 2. Authorized due time check.
        if now < self.scheduled_at {
            return PublicationDecision::NotYetDue {
                scheduled_at: self.scheduled_at,
            };
        }

        // 3. Baseline version identity check (catches intermediate & ABA 30->7->30 changes).
        if live_baseline_version != self.baseline_version_id {
            return PublicationDecision::Blocked(PublicationBlockedReason::StaleBaseline);
        }

        // 4. Exact draft/revision/approval identity check.
        let Some(head_rev) = draft.current() else {
            return PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval);
        };
        if draft.id() != self.change_id
            || draft.subject() != self.subject
            || head_rev.id() != self.revision_id
            || approval.id() != self.approval_id
            || approval.approver_id() != self.approver_id
            || approval.approved_report().id() != self.preview_id
        {
            return PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval);
        }

        // 5. Launch flag capability readiness check.
        if let ChangeSubject::Flag(_flag) = self.subject
            && head_rev.value() == ChangeValue::Boolean(true)
            && current_report.readiness() != Some(ReadinessStatus::Ready)
        {
            return PublicationDecision::Blocked(PublicationBlockedReason::CapabilityNotDelivered);
        }

        // 6. Current impact evidence vs approved report comparison.
        match approval.eligibility(current_report) {
            ApprovalEligibility::Eligible => PublicationDecision::ReadyToPublish {
                value: head_rev.value(),
                scheduled_at: self.scheduled_at,
                executed_at: now,
            },
            ApprovalEligibility::RequiresReapproval => {
                PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval)
            }
            ApprovalEligibility::EvidenceUnavailable => {
                PublicationDecision::Blocked(PublicationBlockedReason::EvidenceUnavailable)
            }
        }
    }

    /// # Errors
    /// Rejects non-pending/blocked states or invalid transitions.
    pub fn mark_completed(
        &mut self,
        version_id: VersionId,
        completed_at: OffsetDateTime,
    ) -> Result<(), DomainError> {
        match self.state {
            PublicationState::Pending | PublicationState::Blocked => {
                if completed_at < self.scheduled_at {
                    return Err(DomainError::conflict(ErrorCode::StaleRevision));
                }
                self.state = PublicationState::Completed;
                self.blocked_reason = None;
                self.completed_version_id = Some(version_id);
                self.completed_at = Some(completed_at);
                Ok(())
            }
            PublicationState::Cancelled | PublicationState::Completed => {
                Err(DomainError::conflict(ErrorCode::StaleRevision))
            }
        }
    }

    /// # Errors
    /// Rejects terminal states.
    pub fn mark_blocked(&mut self, reason: PublicationBlockedReason) -> Result<(), DomainError> {
        match self.state {
            PublicationState::Pending | PublicationState::Blocked => {
                self.state = PublicationState::Blocked;
                self.blocked_reason = Some(reason);
                Ok(())
            }
            PublicationState::Cancelled | PublicationState::Completed => {
                Err(DomainError::conflict(ErrorCode::StaleRevision))
            }
        }
    }

    /// # Errors
    /// Rejects already completed states.
    pub fn mark_cancelled(
        &mut self,
        reason: PublicationCancellationReason,
        cancelled_at: OffsetDateTime,
    ) -> Result<(), DomainError> {
        match self.state {
            PublicationState::Pending | PublicationState::Blocked => {
                self.state = PublicationState::Cancelled;
                self.blocked_reason = None;
                self.cancellation_reason = Some(reason);
                self.cancelled_at = Some(cancelled_at);
                Ok(())
            }
            PublicationState::Cancelled => Ok(()),
            PublicationState::Completed => Err(DomainError::conflict(ErrorCode::StaleRevision)),
        }
    }

    /// # Errors
    /// Conditionally reopens a retryable blocked request after current checks pass.
    pub fn reopen_for_retry(&mut self) -> Result<(), DomainError> {
        match self.state {
            PublicationState::Pending => Ok(()),
            PublicationState::Blocked => {
                self.state = PublicationState::Pending;
                self.blocked_reason = None;
                Ok(())
            }
            PublicationState::Cancelled | PublicationState::Completed => {
                Err(DomainError::conflict(ErrorCode::StaleRevision))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PublicationBlockedReason, PublicationCancellationReason, PublicationDecision,
        PublicationRequest, PublicationState,
    };
    use crate::domain::{
        admin_state::{AdminState, Eligibility, Invalidation, SecurityEpoch},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        flag::FlagKey,
        flag_readiness::CapabilityReadiness,
        scheduled_time::ScheduledTime,
        settings::SettingKey,
    };
    use kernel::{
        error::ErrorCode,
        ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    };
    use std::str::FromStr;
    use time::{Duration, OffsetDateTime, macros::datetime};

    fn id<T: FromStr>(n: u16) -> T {
        format!("019a53a0-6000-7000-8000-{n:012x}")
            .parse()
            .ok()
            .unwrap()
    }

    fn active_admin(n: u16, epoch: u64) -> AdminState {
        AdminState::new(id(n), Eligibility::Active, SecurityEpoch::new(epoch))
    }

    fn build_draft(
        change_n: u16,
        subject: ChangeSubject,
        baseline: VersionId,
        rev_n: u16,
        value: ChangeValue,
        schedule: Option<ScheduledTime>,
    ) -> ChangeDraft {
        let change_id = id::<ChangeId>(change_n);
        let creator = id::<AdminId>(1);
        ChangeDraft::new(change_id, subject, baseline, creator)
            .append_revision(
                ChangeRevision::new(
                    id::<RevisionId>(rev_n),
                    change_id,
                    1,
                    value,
                    schedule,
                    creator,
                    datetime!(2026-01-01 00:00 UTC),
                ),
                None,
            )
            .unwrap()
    }

    fn build_report(
        preview_n: u16,
        draft: &ChangeDraft,
        at: OffsetDateTime,
        evidence: Vec<PopulationEvidence>,
    ) -> PreviewReport {
        PreviewReport::new(
            id::<PreviewId>(preview_n),
            draft,
            id::<AdminId>(2),
            ImpactProvenance::new("policy/v1", "ledger", at).unwrap(),
            EffectRule::new("preserve-existing/new-only").unwrap(),
            evidence,
        )
        .unwrap()
    }

    fn build_approval(approval_n: u16, approver_n: u16, report: &PreviewReport) -> Approval {
        Approval::new(
            id::<ApprovalId>(approval_n),
            id::<AdminId>(approver_n),
            report,
            datetime!(2026-01-01 01:00 UTC),
        )
        .unwrap()
    }

    #[test]
    fn approved_change_publishes_only_at_authorised_time() {
        let now = datetime!(2026-01-01 01:00 UTC);
        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();
        assert_eq!(schedule.utc(), datetime!(2026-01-01 02:00 UTC));
        let baseline = id::<VersionId>(10);
        let draft = build_draft(
            20,
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            baseline,
            21,
            ChangeValue::Number(12),
            Some(schedule.clone()),
        );
        let report = build_report(22, &draft, now, vec![PopulationEvidence::known("items", 0)]);
        let approval = build_approval(23, 3, &report);
        let scheduler = active_admin(4, 7);

        let mut request = PublicationRequest::new_scheduled(
            id::<PublicationId>(24),
            &scheduler,
            &draft,
            &approval,
            &report,
            baseline,
            &schedule,
            None,
        )
        .unwrap();

        assert_eq!(request.state(), PublicationState::Pending);
        assert_eq!(request.scheduled_at(), schedule.utc());
        assert_eq!(request.zone(), "Asia/Tehran");
        assert_eq!(request.scheduling_admin_id(), scheduler.id());
        assert_eq!(request.scheduling_security_epoch(), SecurityEpoch::new(7));
        assert_eq!(request.approver_id(), approval.approver_id());

        // Before scheduled_at: NotYetDue
        let before = schedule.utc() - Duration::seconds(1);
        assert_eq!(
            request.evaluate_execution(&scheduler, &draft, &approval, &report, baseline, before),
            PublicationDecision::NotYetDue {
                scheduled_at: schedule.utc()
            }
        );

        // At or after scheduled_at: ReadyToPublish with distinct scheduled_at and executed_at
        let executed_at = schedule.utc() + Duration::minutes(5);
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &report,
                baseline,
                executed_at
            ),
            PublicationDecision::ReadyToPublish {
                value: ChangeValue::Number(12),
                scheduled_at: schedule.utc(),
                executed_at,
            }
        );

        let published_version = id::<VersionId>(25);
        request
            .mark_completed(published_version, executed_at)
            .unwrap();
        assert_eq!(request.state(), PublicationState::Completed);
        assert_eq!(request.completed_version_id(), Some(published_version));
        assert_eq!(request.completed_at(), Some(executed_at));
        assert_ne!(request.scheduled_at(), executed_at);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn scheduled_publish_rejects_invalidated_approval() {
        let now = datetime!(2026-01-01 01:00 UTC);
        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();
        let baseline = id::<VersionId>(10);
        let draft = build_draft(
            30,
            ChangeSubject::Setting(SettingKey::BuyerTempPhotoDays),
            baseline,
            31,
            ChangeValue::Number(7),
            Some(schedule.clone()),
        );
        let reviewed = build_report(
            32,
            &draft,
            now,
            vec![
                PopulationEvidence::known("changed_count", 2),
                PopulationEvidence::known("already_due_count", 0),
            ],
        );
        let approval = build_approval(33, 3, &reviewed);
        let scheduler = active_admin(4, 1);

        let mut request = PublicationRequest::new_scheduled(
            id::<PublicationId>(34),
            &scheduler,
            &draft,
            &approval,
            &reviewed,
            baseline,
            &schedule,
            None,
        )
        .unwrap();

        // 1. Draft edited after approval -> invalidated approval
        let edited_draft = draft
            .append_revision(
                ChangeRevision::new(
                    id::<RevisionId>(35),
                    draft.id(),
                    2,
                    ChangeValue::Number(14),
                    Some(schedule.clone()),
                    id::<AdminId>(1),
                    now + Duration::minutes(10),
                ),
                draft.head(),
            )
            .unwrap();
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &edited_draft,
                &approval,
                &reviewed,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval)
        );

        // 2. Destructive impact count changed at execution time -> invalidated approval
        let changed_evidence = build_report(
            36,
            &draft,
            schedule.utc(),
            vec![
                PopulationEvidence::known("changed_count", 5),
                PopulationEvidence::known("already_due_count", 0),
            ],
        );
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &changed_evidence,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval)
        );

        // 3. Unavailable evidence at execution time -> blocked (EvidenceUnavailable)
        let unavailable_evidence = build_report(
            37,
            &draft,
            schedule.utc(),
            vec![PopulationEvidence::unavailable("changed_count")],
        );
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &unavailable_evidence,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Blocked(PublicationBlockedReason::EvidenceUnavailable)
        );

        request
            .mark_blocked(PublicationBlockedReason::InvalidatedApproval)
            .unwrap();
        assert_eq!(request.state(), PublicationState::Blocked);
        assert_eq!(
            request.blocked_reason(),
            Some(PublicationBlockedReason::InvalidatedApproval)
        );
    }

    #[test]
    fn scheduled_change_blocks_when_live_baseline_changes() {
        let now = datetime!(2026-01-01 01:00 UTC);
        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();
        let v_initial_30 = id::<VersionId>(100);
        let v_middle_7 = id::<VersionId>(101);
        let v_reverted_30 = id::<VersionId>(102);

        let draft = build_draft(
            40,
            ChangeSubject::Setting(SettingKey::BuyerTempPhotoDays),
            v_initial_30,
            41,
            ChangeValue::Number(14),
            Some(schedule.clone()),
        );
        let report = build_report(
            42,
            &draft,
            now,
            vec![
                PopulationEvidence::known("changed_count", 0),
                PopulationEvidence::known("already_due_count", 0),
            ],
        );
        let approval = build_approval(43, 3, &report);
        let scheduler = active_admin(4, 1);

        let request = PublicationRequest::new_scheduled(
            id::<PublicationId>(44),
            &scheduler,
            &draft,
            &approval,
            &report,
            v_initial_30,
            &schedule,
            None,
        )
        .unwrap();

        // Intermediate change 30 -> 7 blocks due to StaleBaseline
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &report,
                v_middle_7,
                schedule.utc(),
            ),
            PublicationDecision::Blocked(PublicationBlockedReason::StaleBaseline)
        );

        // ABA sequence 30 -> 7 -> 30 (value is 30 again, but VersionId is v_reverted_30 != v_initial_30)
        // Must still block on StaleBaseline because baseline identity is VersionId, never raw value!
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &report,
                v_reverted_30,
                schedule.utc(),
            ),
            PublicationDecision::Blocked(PublicationBlockedReason::StaleBaseline)
        );

        // Unrelated subject changes do not change this subject's live_baseline_version (v_initial_30)
        // and therefore do not invalidate an otherwise valid approval.
        let later_same_evidence = build_report(
            45,
            &draft,
            schedule.utc(),
            vec![
                PopulationEvidence::known("changed_count", 0),
                PopulationEvidence::known("already_due_count", 0),
            ],
        );
        assert_eq!(
            request.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &later_same_evidence,
                v_initial_30,
                schedule.utc(),
            ),
            PublicationDecision::ReadyToPublish {
                value: ChangeValue::Number(14),
                scheduled_at: schedule.utc(),
                executed_at: schedule.utc(),
            }
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn revoked_admin_scheduled_change_is_cancelled_before_execution() {
        let now = datetime!(2026-01-01 01:00 UTC);
        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();
        let baseline = id::<VersionId>(50);
        let draft = build_draft(
            51,
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            baseline,
            52,
            ChangeValue::Number(15),
            Some(schedule.clone()),
        );
        let report = build_report(53, &draft, now, vec![PopulationEvidence::known("items", 0)]);
        let approval = build_approval(54, 3, &report);
        let scheduler = active_admin(4, 5);

        let mut request = PublicationRequest::new_scheduled(
            id::<PublicationId>(55),
            &scheduler,
            &draft,
            &approval,
            &report,
            baseline,
            &schedule,
            None,
        )
        .unwrap();

        // Case 1: Deactivated scheduler -> Cancelled
        let mut deactivated = scheduler.clone();
        deactivated
            .invalidate(
                SecurityEpoch::new(5),
                SecurityEpoch::new(6),
                Invalidation::Deactivate,
            )
            .unwrap();
        assert_eq!(
            request.evaluate_execution(
                &deactivated,
                &draft,
                &approval,
                &report,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Cancelled(
                PublicationCancellationReason::SchedulingAdminDeactivated
            )
        );

        // Case 2: Deactivated then reactivated (epoch 6 != captured epoch 5) -> Cancelled
        let mut reactivated = deactivated.clone();
        reactivated.restore(SecurityEpoch::new(6)).unwrap();
        assert!(reactivated.is_eligible());
        assert_eq!(
            request.evaluate_execution(
                &reactivated,
                &draft,
                &approval,
                &report,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Cancelled(
                PublicationCancellationReason::SchedulingAdminEpochChanged
            )
        );

        // Case 3: Revoked scheduler -> Cancelled
        let mut revoked = scheduler.clone();
        revoked
            .invalidate(
                SecurityEpoch::new(5),
                SecurityEpoch::new(6),
                Invalidation::Revoke,
            )
            .unwrap();
        assert_eq!(
            request.evaluate_execution(
                &revoked,
                &draft,
                &approval,
                &report,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Cancelled(PublicationCancellationReason::SchedulingAdminRevoked)
        );

        // Case 4: Revoked then restored (epoch 6 != captured epoch 5) -> Cancelled
        let mut restored = revoked.clone();
        restored.restore(SecurityEpoch::new(6)).unwrap();
        assert!(restored.is_eligible());
        assert_eq!(
            request.evaluate_execution(
                &restored,
                &draft,
                &approval,
                &report,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Cancelled(
                PublicationCancellationReason::SchedulingAdminEpochChanged
            )
        );

        // Precedence: confirmed invalid scheduling authority takes precedence over unavailable evidence
        let unavailable = build_report(
            56,
            &draft,
            schedule.utc(),
            vec![PopulationEvidence::unavailable("items")],
        );
        assert_eq!(
            request.evaluate_execution(
                &revoked,
                &draft,
                &approval,
                &unavailable,
                baseline,
                schedule.utc(),
            ),
            PublicationDecision::Cancelled(PublicationCancellationReason::SchedulingAdminRevoked)
        );

        // Terminal cancellation state transition
        request
            .mark_cancelled(
                PublicationCancellationReason::SchedulingAdminRevoked,
                schedule.utc(),
            )
            .unwrap();
        assert_eq!(request.state(), PublicationState::Cancelled);
        assert_eq!(
            request.cancellation_reason(),
            Some(PublicationCancellationReason::SchedulingAdminRevoked)
        );
        assert_eq!(request.cancelled_at(), Some(schedule.utc()));

        // Terminal cancelled request cannot be reopened or completed or blocked
        assert!(
            request
                .mark_completed(id::<VersionId>(57), schedule.utc())
                .is_err()
        );
        assert!(
            request
                .mark_blocked(PublicationBlockedReason::StaleBaseline)
                .is_err()
        );

        // Same scheduler (even if restored) cannot reschedule their own cancelled publication
        let next_schedule =
            ScheduledTime::from_console("2026-01-01T06:30", Some("Asia/Tehran"), schedule.utc())
                .unwrap();
        let next_draft = build_draft(
            58,
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            baseline,
            59,
            ChangeValue::Number(15),
            Some(next_schedule.clone()),
        );
        let next_report = build_report(
            60,
            &next_draft,
            schedule.utc(),
            vec![PopulationEvidence::known("items", 0)],
        );
        let next_approval = build_approval(61, 3, &next_report);
        assert!(
            PublicationRequest::new_scheduled(
                id::<PublicationId>(62),
                &restored,
                &next_draft,
                &next_approval,
                &next_report,
                baseline,
                &next_schedule,
                Some(&request),
            )
            .is_err()
        );

        // Another active verified administrator CAN reschedule a cancelled request with a new PublicationId
        let other_admin = active_admin(9, 1);
        let rescheduled = PublicationRequest::new_scheduled(
            id::<PublicationId>(63),
            &other_admin,
            &next_draft,
            &next_approval,
            &next_report,
            baseline,
            &next_schedule,
            Some(&request),
        )
        .unwrap();
        assert_eq!(rescheduled.reschedules_publication_id(), Some(request.id()));
        assert_eq!(rescheduled.scheduling_admin_id(), other_admin.id());
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn urgent_foundation_change_still_requires_review() {
        let now = datetime!(2026-01-01 01:00 UTC);
        let baseline = id::<VersionId>(70);
        let draft = build_draft(
            71,
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            baseline,
            72,
            ChangeValue::Number(10),
            None,
        );
        let report = build_report(73, &draft, now, vec![PopulationEvidence::known("items", 0)]);
        let approval = build_approval(74, 3, &report);
        let scheduler = active_admin(4, 1);

        // Urgent publication with valid exact preview & approval succeeds
        let urgent_ok = PublicationRequest::new_immediate(
            id::<PublicationId>(75),
            &scheduler,
            &draft,
            &approval,
            &report,
            baseline,
            now,
            true,
        )
        .unwrap();
        assert!(urgent_ok.is_urgent());
        assert_eq!(
            urgent_ok.evaluate_execution(&scheduler, &draft, &approval, &report, baseline, now),
            PublicationDecision::ReadyToPublish {
                value: ChangeValue::Number(10),
                scheduled_at: now,
                executed_at: now,
            }
        );

        // Urgent publication cannot bypass mismatched revision/approval
        let unapproved_draft = draft
            .append_revision(
                ChangeRevision::new(
                    id::<RevisionId>(76),
                    draft.id(),
                    2,
                    ChangeValue::Number(8),
                    None,
                    id::<AdminId>(1),
                    now,
                ),
                draft.head(),
            )
            .unwrap();
        assert_eq!(
            PublicationRequest::new_immediate(
                id::<PublicationId>(77),
                &scheduler,
                &unapproved_draft,
                &approval,
                &report,
                baseline,
                now,
                true,
            )
            .unwrap_err()
            .code(),
            ErrorCode::StaleRevision
        );

        // Urgent publication cannot enable a not-delivered launch flag
        let flag_draft = build_draft(
            78,
            ChangeSubject::Flag(FlagKey::Ticketing),
            baseline,
            79,
            ChangeValue::Boolean(true),
            None,
        );
        let provenance = ImpactProvenance::new(
            "flag-capability-readiness/v1",
            "registered-capability-evidence",
            now,
        )
        .unwrap();
        let readiness = CapabilityReadiness::not_delivered(
            FlagKey::Ticketing,
            flag_draft.head().unwrap(),
            baseline,
            provenance.clone(),
        );
        let flag_report = PreviewReport::new_with_readiness(
            id::<PreviewId>(80),
            &flag_draft,
            id::<AdminId>(2),
            provenance,
            EffectRule::new("capability-not-delivered/enablement-blocked").unwrap(),
            vec![],
            Some(readiness.status()),
        )
        .unwrap();
        let flag_approval = build_approval(81, 3, &flag_report);
        assert!(
            PublicationRequest::new_immediate(
                id::<PublicationId>(82),
                &scheduler,
                &flag_draft,
                &flag_approval,
                &flag_report,
                baseline,
                now,
                true,
            )
            .is_err()
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn publication_requires_exact_review_and_authorised_time() {
        use proptest::prelude::*;

        let now = datetime!(2026-01-01 01:00 UTC);
        // Scheduled-time rules from T281: nonexistent DST spring-forward, ambiguous fall-back, past UTC, naive JSON
        assert!(
            ScheduledTime::from_console("2026-03-29T02:30", Some("Europe/Berlin"), now).is_err()
        );
        assert!(
            ScheduledTime::from_console("2026-10-25T02:30", Some("Europe/Berlin"), now).is_err()
        );
        assert!(ScheduledTime::from_console("2025-12-31T23:00", Some("Asia/Tehran"), now).is_err());
        assert!(ScheduledTime::from_json("2026-01-01T05:30:00", now).is_err());

        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();

        let mut runner = proptest::test_runner::TestRunner::deterministic();
        runner
            .run(
                &(
                    1u16..50,
                    51u16..100,
                    101u16..150,
                    1u64..20,
                    0u64..10,
                    1u64..10,
                    any::<bool>(),
                ),
                |(base_a, base_b, base_c, epoch, count, delta, urgent)| {
                    let v_a = id::<VersionId>(base_a);
                    let v_b = id::<VersionId>(base_b);
                    let v_c = id::<VersionId>(base_c);
                    prop_assume!(v_a != v_b && v_a != v_c);

                    let draft = build_draft(
                        200,
                        ChangeSubject::Setting(SettingKey::BuyerTempPhotoDays),
                        v_a,
                        201,
                        ChangeValue::Number(14),
                        Some(schedule.clone()),
                    );
                    let report = build_report(
                        202,
                        &draft,
                        now,
                        vec![
                            PopulationEvidence::known("changed_count", count),
                            PopulationEvidence::known("already_due_count", 0),
                        ],
                    );
                    let approval = build_approval(203, 3, &report);
                    let scheduler = active_admin(4, epoch);

                    let req = PublicationRequest::new_scheduled(
                        id::<PublicationId>(204),
                        &scheduler,
                        &draft,
                        &approval,
                        &report,
                        v_a,
                        &schedule,
                        None,
                    )
                    .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

                    // ABA baseline sequence (v_a -> v_b -> v_c) invalidates approval even if value is restored
                    prop_assert_eq!(
                        req.evaluate_execution(
                            &scheduler,
                            &draft,
                            &approval,
                            &report,
                            v_c,
                            schedule.utc(),
                        ),
                        PublicationDecision::Blocked(PublicationBlockedReason::StaleBaseline)
                    );

                    // Changed evidence count invalidates approval
                    let changed_report = build_report(
                        205,
                        &draft,
                        schedule.utc(),
                        vec![
                            PopulationEvidence::known("changed_count", count + delta),
                            PopulationEvidence::known("already_due_count", 0),
                        ],
                    );
                    prop_assert_eq!(
                        req.evaluate_execution(
                            &scheduler,
                            &draft,
                            &approval,
                            &changed_report,
                            v_a,
                            schedule.utc(),
                        ),
                        PublicationDecision::Blocked(PublicationBlockedReason::InvalidatedApproval)
                    );

                    // Immediate urgent or normal still requires matching baseline
                    prop_assert!(
                        PublicationRequest::new_immediate(
                            id::<PublicationId>(206),
                            &scheduler,
                            &draft,
                            &approval,
                            &report,
                            v_b,
                            now,
                            urgent,
                        )
                        .is_err()
                    );

                    Ok(())
                },
            )
            .unwrap();
    }
}
