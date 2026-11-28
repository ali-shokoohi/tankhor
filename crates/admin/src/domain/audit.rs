//! Typed, append-only audit values; no free-text or secret-bearing snapshots.
//! FR-021/024, AC-ADM-024; persistence and workflow authority are separate slices.

use kernel::{
    error::{DomainError, ErrorCode},
    ids::{
        AdminId, ApprovalId, AuditId, ChangeId, CoordinatorId, PreviewId, PublicationId,
        RevisionId, VersionId,
    },
};
use std::str::FromStr;
use time::OffsetDateTime;

/// Internal attribution, never a phone number or client-provided display name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Admin(AdminId),
    RecoveryCoordinator(CoordinatorId),
}

/// Closed event identifiers, extended by their driving workflow tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    OtpRequested,
    PrimaryVerified,
    SignedIn,
    EnrollmentStarted,
    EnrollmentConfirmed,
    Invited,
    Recovered,
    RestoreEnrollmentGranted,
    MaintenanceEnrollmentCompleted,
    Published,
    ScheduledCancelled,
    Scheduled,
    Approved,
    RollbackCreated,
    FoundationSeeded,
    DraftSaved,
    Previewed,
}

/// Typed internal subject references only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Admin(AdminId),
    Publication(PublicationId),
    Change(ChangeId),
}

/// Safe authentication-factor name, never its proof/material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factor {
    Passkey,
    Totp,
}

/// Trusted scheduled executor; not parsed from a client string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Executor {
    SystemWorker,
}

/// Managed reason identifiers shared by FA/EN presentation resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonCode {
    Authentication,
    AdminAddition,
    AdminRecovery,
    AdminRevoked,
    ScheduledPublication,
    FoundationSeed,
    DraftChange,
    PreviewAssessment,
    ChangeApproval,
    ChangeScheduled,
    RollbackCreated,
}

impl ReasonCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Authentication => "authentication",
            Self::AdminAddition => "admin_addition",
            Self::AdminRecovery => "admin_recovery",
            Self::AdminRevoked => "admin_revoked",
            Self::ScheduledPublication => "scheduled_publication",
            Self::FoundationSeed => "foundation_seed",
            Self::DraftChange => "draft_change",
            Self::PreviewAssessment => "preview_assessment",
            Self::ChangeApproval => "change_approval",
            Self::ChangeScheduled => "change_scheduled",
            Self::RollbackCreated => "rollback_created",
        }
    }

    /// Locale-independent Fluent identifier; never an operator's free-text reason.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Authentication => "console-reason-authentication",
            Self::AdminAddition => "console-reason-admin-addition",
            Self::AdminRecovery => "console-reason-admin-recovery",
            Self::AdminRevoked => "console-reason-admin-revoked",
            Self::ScheduledPublication => "console-reason-scheduled-publication",
            Self::FoundationSeed => "console-reason-foundation-seed",
            Self::DraftChange => "console-reason-draft-change",
            Self::PreviewAssessment => "console-reason-preview-assessment",
            Self::ChangeApproval => "console-reason-change-approval",
            Self::ChangeScheduled => "console-reason-change-scheduled",
            Self::RollbackCreated => "console-reason-rollback-created",
        }
    }
}

impl FromStr for ReasonCode {
    type Err = DomainError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "authentication" => Ok(Self::Authentication),
            "admin_addition" => Ok(Self::AdminAddition),
            "admin_recovery" => Ok(Self::AdminRecovery),
            "admin_revoked" => Ok(Self::AdminRevoked),
            "scheduled_publication" => Ok(Self::ScheduledPublication),
            "foundation_seed" => Ok(Self::FoundationSeed),
            "draft_change" => Ok(Self::DraftChange),
            "preview_assessment" => Ok(Self::PreviewAssessment),
            "change_approval" => Ok(Self::ChangeApproval),
            "change_scheduled" => Ok(Self::ChangeScheduled),
            "rollback_created" => Ok(Self::RollbackCreated),
            _ => Err(invalid()),
        }
    }
}

/// Allowlisted before/after and attribution; no arbitrary JSON or text payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditMetadata<S = ScheduleMetadata> {
    None,
    Factor(Factor),
    Invitation {
        before: Option<crate::domain::admin_state::Eligibility>,
        after: crate::domain::admin_state::Eligibility,
    },
    Enrollment {
        before: crate::domain::admin_state::Eligibility,
        after: crate::domain::admin_state::Eligibility,
        factor: Factor,
    },
    Eligibility {
        before: bool,
        after: bool,
    },
    Scheduled(ScheduledMetadata),
    Draft(DraftMetadata),
    Preview(PreviewMetadata),
    Approval(ApprovalMetadata),
    Schedule(S),
    Rollback(RollbackMetadata),
}

/// Exact reviewed revision, baseline and canonical digest; no evidence payload text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewMetadata {
    revision_id: RevisionId,
    baseline_version: VersionId,
    digest: crate::domain::change_hash::RevisionDigest,
}

impl PreviewMetadata {
    #[must_use]
    pub const fn new(
        revision_id: RevisionId,
        baseline_version: VersionId,
        digest: crate::domain::change_hash::RevisionDigest,
    ) -> Self {
        Self {
            revision_id,
            baseline_version,
            digest,
        }
    }
    #[must_use]
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }
    #[must_use]
    pub const fn baseline_version(&self) -> VersionId {
        self.baseline_version
    }
    #[must_use]
    pub const fn digest(&self) -> crate::domain::change_hash::RevisionDigest {
        self.digest
    }
}

/// Exact reviewed revision, baseline and approval identity; no evidence payload text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalMetadata {
    revision_id: RevisionId,
    baseline_version: VersionId,
    preview_id: PreviewId,
}

impl ApprovalMetadata {
    #[must_use]
    pub const fn new(
        revision_id: RevisionId,
        baseline_version: VersionId,
        preview_id: PreviewId,
    ) -> Self {
        Self {
            revision_id,
            baseline_version,
            preview_id,
        }
    }
    #[must_use]
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }
    #[must_use]
    pub const fn baseline_version(&self) -> VersionId {
        self.baseline_version
    }
    #[must_use]
    pub const fn preview_id(&self) -> PreviewId {
        self.preview_id
    }
}

/// Rollback preserves exact historical version identity; no arbitrary text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackMetadata {
    historical_version_id: VersionId,
    new_revision_id: RevisionId,
    baseline_version: VersionId,
}

impl RollbackMetadata {
    #[must_use]
    pub const fn new(
        historical_version_id: VersionId,
        new_revision_id: RevisionId,
        baseline_version: VersionId,
    ) -> Self {
        Self {
            historical_version_id,
            new_revision_id,
            baseline_version,
        }
    }
    #[must_use]
    pub const fn historical_version_id(&self) -> VersionId {
        self.historical_version_id
    }
    #[must_use]
    pub const fn new_revision_id(&self) -> RevisionId {
        self.new_revision_id
    }
    #[must_use]
    pub const fn baseline_version(&self) -> VersionId {
        self.baseline_version
    }
}

/// Scheduled publication identity: exact revision, approval, UTC instant and display zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleMetadata {
    revision_id: RevisionId,
    approval_id: ApprovalId,
    scheduled_at: crate::domain::scheduled_time::ScheduledTime,
}

impl ScheduleMetadata {
    #[must_use]
    pub const fn new(
        revision_id: RevisionId,
        approval_id: ApprovalId,
        scheduled_at: crate::domain::scheduled_time::ScheduledTime,
    ) -> Self {
        Self {
            revision_id,
            approval_id,
            scheduled_at,
        }
    }
    #[must_use]
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }
    #[must_use]
    pub const fn approval_id(&self) -> ApprovalId {
        self.approval_id
    }
    #[must_use]
    pub const fn scheduled_at(&self) -> &crate::domain::scheduled_time::ScheduledTime {
        &self.scheduled_at
    }
}

/// Exact typed draft identity and before/after values; no operator free text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftMetadata {
    before: Option<crate::domain::change_revision::ChangeValue>,
    after: crate::domain::change_revision::ChangeValue,
    baseline_version: VersionId,
    revision_id: RevisionId,
    scheduled_at: Option<crate::domain::scheduled_time::ScheduledTime>,
}

impl DraftMetadata {
    #[must_use]
    pub const fn new(
        before: Option<crate::domain::change_revision::ChangeValue>,
        after: crate::domain::change_revision::ChangeValue,
        baseline_version: VersionId,
        revision_id: RevisionId,
        scheduled_at: Option<crate::domain::scheduled_time::ScheduledTime>,
    ) -> Self {
        Self {
            before,
            after,
            baseline_version,
            revision_id,
            scheduled_at,
        }
    }
    #[must_use]
    pub const fn before(&self) -> Option<crate::domain::change_revision::ChangeValue> {
        self.before
    }
    #[must_use]
    pub const fn after(&self) -> crate::domain::change_revision::ChangeValue {
        self.after
    }
    #[must_use]
    pub const fn baseline_version(&self) -> VersionId {
        self.baseline_version
    }
    #[must_use]
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }
    #[must_use]
    pub const fn scheduled_at(&self) -> Option<&crate::domain::scheduled_time::ScheduledTime> {
        self.scheduled_at.as_ref()
    }
}

/// Fields are private so no external executor identity can be inserted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledMetadata {
    scheduler: AdminId,
    approver: AdminId,
    executor: Executor,
    scheduled_at: OffsetDateTime,
    executed_at: OffsetDateTime,
}

impl ScheduledMetadata {
    #[must_use]
    pub const fn scheduled_at(&self) -> OffsetDateTime {
        self.scheduled_at
    }

    #[must_use]
    pub const fn executed_at(&self) -> OffsetDateTime {
        self.executed_at
    }
}

impl AuditMetadata {
    #[must_use]
    pub const fn scheduled(
        scheduler: AdminId,
        approver: AdminId,
        scheduled_at: OffsetDateTime,
        executed_at: OffsetDateTime,
    ) -> Self {
        Self::Scheduled(ScheduledMetadata {
            scheduler,
            approver,
            executor: Executor::SystemWorker,
            scheduled_at,
            executed_at,
        })
    }

    /// Parse only the safe factor field. Other metadata requires typed constructors.
    ///
    /// # Errors
    /// Rejects unknown/duplicate keys, free-text snapshots and secret-bearing values.
    pub fn from_fields(fields: &[(&str, &str)]) -> Result<Self, DomainError> {
        match fields {
            [] => Ok(Self::None),
            [("factor", "passkey")] => Ok(Self::Factor(Factor::Passkey)),
            [("factor", "totp")] => Ok(Self::Factor(Factor::Totp)),
            _ => Err(invalid()),
        }
    }
}

impl<S> AuditMetadata<S> {
    #[must_use]
    pub const fn executor(&self) -> Option<Executor> {
        match self {
            Self::Scheduled(metadata) => Some(metadata.executor),
            _ => None,
        }
    }

    #[must_use]
    pub const fn approver(&self) -> Option<AdminId> {
        match self {
            Self::Scheduled(metadata) => Some(metadata.approver),
            _ => None,
        }
    }
}

/// Incomplete boundary input cannot be persisted as an `AuditEntry`.
#[derive(Debug, Clone)]
pub struct AuditInput {
    pub id: AuditId,
    pub event_key: AuditId,
    pub actor: Option<Actor>,
    pub action: Option<AuditAction>,
    pub subject: Option<Subject>,
    pub occurred_at: Option<OffsetDateTime>,
    pub reason: Option<ReasonCode>,
    pub metadata: AuditMetadata,
}

/// Immutable validated event with complete safe attribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<M = AuditMetadata> {
    id: AuditId,
    event_key: AuditId,
    actor: Actor,
    action: AuditAction,
    subject: Subject,
    occurred_at: OffsetDateTime,
    reason: ReasonCode,
    metadata: M,
}

impl TryFrom<AuditInput> for AuditEntry {
    type Error = DomainError;

    fn try_from(input: AuditInput) -> Result<Self, Self::Error> {
        let entry = Self {
            id: input.id,
            event_key: input.event_key,
            actor: input.actor.ok_or_else(invalid)?,
            action: input.action.ok_or_else(invalid)?,
            subject: input.subject.ok_or_else(invalid)?,
            occurred_at: input
                .occurred_at
                .ok_or_else(invalid)?
                .to_offset(time::UtcOffset::UTC),
            reason: input.reason.ok_or_else(invalid)?,
            metadata: input.metadata,
        };
        if !entry.valid_payload() {
            return Err(invalid());
        }
        Ok(entry)
    }
}

impl AuditEntry {
    fn valid_payload(&self) -> bool {
        match self.actor {
            Actor::RecoveryCoordinator(_) => {
                return matches!(
                    (&self.action, &self.subject, &self.reason, &self.metadata),
                    (
                        AuditAction::RestoreEnrollmentGranted,
                        Subject::Admin(_),
                        ReasonCode::AdminRecovery,
                        AuditMetadata::None
                    )
                );
            }
            Actor::Admin(_) => (),
        }
        match (&self.action, &self.subject, &self.metadata) {
            (
                AuditAction::OtpRequested | AuditAction::PrimaryVerified,
                Subject::Admin(target),
                AuditMetadata::None,
            )
            | (
                AuditAction::SignedIn | AuditAction::EnrollmentStarted,
                Subject::Admin(target),
                AuditMetadata::Factor(_),
            ) => self.actor == Actor::Admin(*target) && self.reason == ReasonCode::Authentication,
            (
                AuditAction::MaintenanceEnrollmentCompleted,
                Subject::Admin(target),
                AuditMetadata::Factor(_),
            ) => self.actor == Actor::Admin(*target) && self.reason == ReasonCode::AdminRecovery,
            (
                AuditAction::EnrollmentConfirmed,
                Subject::Admin(target),
                AuditMetadata::Enrollment { before, after, .. },
            ) => {
                self.actor == Actor::Admin(*target)
                    && self.reason == ReasonCode::Authentication
                    && matches!(
                        before,
                        crate::domain::admin_state::Eligibility::Invited
                            | crate::domain::admin_state::Eligibility::Recovering
                    )
                    && *after == crate::domain::admin_state::Eligibility::Active
            }
            (
                AuditAction::Invited,
                Subject::Admin(target),
                AuditMetadata::Invitation {
                    before: None,
                    after,
                },
            ) => {
                self.actor != Actor::Admin(*target)
                    && self.reason == ReasonCode::AdminAddition
                    && *after == crate::domain::admin_state::Eligibility::Invited
            }
            (AuditAction::Recovered, Subject::Admin(_), AuditMetadata::Eligibility { .. }) => {
                self.reason == ReasonCode::AdminRecovery
            }
            (
                AuditAction::Published | AuditAction::ScheduledCancelled,
                Subject::Publication(_),
                AuditMetadata::Scheduled(metadata),
            ) => {
                self.actor == Actor::Admin(metadata.scheduler)
                    && self.occurred_at == metadata.executed_at
                    && metadata.executed_at >= metadata.scheduled_at
                    && self.reason
                        == if self.action == AuditAction::ScheduledCancelled {
                            ReasonCode::AdminRevoked
                        } else {
                            ReasonCode::ScheduledPublication
                        }
            }
            (AuditAction::FoundationSeeded, Subject::Admin(system), AuditMetadata::None) => {
                self.actor == Actor::Admin(*system) && self.reason == ReasonCode::FoundationSeed
            }
            (AuditAction::DraftSaved, Subject::Change(_), AuditMetadata::Draft(_)) => {
                self.reason == ReasonCode::DraftChange
            }
            (AuditAction::Previewed, Subject::Change(_), AuditMetadata::Preview(_)) => {
                self.reason == ReasonCode::PreviewAssessment
            }
            (AuditAction::Approved, Subject::Change(_), AuditMetadata::Approval(_)) => {
                self.reason == ReasonCode::ChangeApproval
            }
            (AuditAction::Scheduled, Subject::Change(_), AuditMetadata::Schedule(metadata)) => {
                self.reason == ReasonCode::ChangeScheduled
                    && AuditZone::parse(metadata.scheduled_at.zone().to_owned()).is_ok()
            }
            (AuditAction::RollbackCreated, Subject::Change(_), AuditMetadata::Rollback(_)) => {
                self.reason == ReasonCode::RollbackCreated
            }
            _ => false,
        }
    }
}

impl<M> AuditEntry<M> {
    #[must_use]
    pub const fn id(&self) -> AuditId {
        self.id
    }

    #[must_use]
    pub const fn event_key(&self) -> AuditId {
        self.event_key
    }

    #[must_use]
    pub const fn actor(&self) -> Actor {
        self.actor
    }

    #[must_use]
    pub const fn action(&self) -> AuditAction {
        self.action
    }

    #[must_use]
    pub const fn subject(&self) -> Subject {
        self.subject
    }

    #[must_use]
    pub const fn occurred_at(&self) -> OffsetDateTime {
        self.occurred_at
    }

    #[must_use]
    pub const fn reason(&self) -> ReasonCode {
        self.reason
    }

    #[must_use]
    pub const fn metadata(&self) -> &M {
        &self.metadata
    }
}

/// A validated exact IANA identifier, retaining its original spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditZone(String);

impl AuditZone {
    /// # Errors
    /// Rejects identifiers outside the case-sensitive supported IANA inventory.
    pub fn parse(value: String) -> Result<Self, DomainError> {
        super::scheduled_time::embedded_zone(&value).ok_or_else(invalid)?;
        Ok(Self(value))
    }
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Missing historical evidence is distinct from any timezone identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneEvidence {
    Known(AuditZone),
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEvidence {
    pub revision_id: RevisionId,
    pub approval_id: ApprovalId,
    pub scheduled_at: OffsetDateTime,
    pub zone: ZoneEvidence,
}

pub type AuditReadMetadata = AuditMetadata<ScheduleEvidence>;
pub type AuditReadEntry = AuditEntry<AuditReadMetadata>;

impl From<AuditEntry> for AuditReadEntry {
    fn from(entry: AuditEntry) -> Self {
        let metadata = match entry.metadata {
            AuditMetadata::None => AuditMetadata::None,
            AuditMetadata::Factor(v) => AuditMetadata::Factor(v),
            AuditMetadata::Invitation { before, after } => {
                AuditMetadata::Invitation { before, after }
            }
            AuditMetadata::Enrollment {
                before,
                after,
                factor,
            } => AuditMetadata::Enrollment {
                before,
                after,
                factor,
            },
            AuditMetadata::Eligibility { before, after } => {
                AuditMetadata::Eligibility { before, after }
            }
            AuditMetadata::Scheduled(v) => AuditMetadata::Scheduled(v),
            AuditMetadata::Draft(v) => AuditMetadata::Draft(v),
            AuditMetadata::Preview(v) => AuditMetadata::Preview(v),
            AuditMetadata::Approval(v) => AuditMetadata::Approval(v),
            AuditMetadata::Rollback(v) => AuditMetadata::Rollback(v),
            AuditMetadata::Schedule(v) => AuditMetadata::Schedule(ScheduleEvidence {
                revision_id: v.revision_id,
                approval_id: v.approval_id,
                scheduled_at: v.scheduled_at.utc(),
                zone: AuditZone::parse(v.scheduled_at.zone().to_owned())
                    .map_or(ZoneEvidence::Unavailable, ZoneEvidence::Known),
            }),
        };
        Self {
            id: entry.id,
            event_key: entry.event_key,
            actor: entry.actor,
            action: entry.action,
            subject: entry.subject,
            occurred_at: entry.occurred_at,
            reason: entry.reason,
            metadata,
        }
    }
}

impl AuditReadEntry {
    /// Recover missing evidence only from the exact immutable approved revision.
    #[must_use]
    pub fn recover_schedule_zone(
        mut self,
        draft: &super::change_revision::ChangeDraft,
        approval: &super::change_approval::Approval,
    ) -> Self {
        let AuditMetadata::Schedule(evidence) = &mut self.metadata else {
            return self;
        };
        if evidence.zone != ZoneEvidence::Unavailable
            || self.subject != Subject::Change(draft.id())
            || approval.id() != evidence.approval_id
            || approval.approved_at() > self.occurred_at
        {
            return self;
        }
        let report = approval.approved_report();
        let Some(revision) = draft
            .revisions()
            .iter()
            .find(|r| r.id() == evidence.revision_id)
        else {
            return self;
        };
        if report.change_id() != draft.id()
            || report.revision_id() != revision.id()
            || report.subject() != draft.subject()
            || report.baseline_version() != draft.baseline_version()
            || revision.created_at() > report.provenance().assessed_at()
            || report.provenance().assessed_at() > approval.approved_at()
        {
            return self;
        }
        let mut reviewed = super::change_revision::ChangeDraft::new(
            draft.id(),
            draft.subject(),
            draft.baseline_version(),
            draft.creator(),
        );
        for historical in draft
            .revisions()
            .iter()
            .take_while(|r| r.revision_number() <= revision.revision_number())
        {
            let Ok(next) = reviewed.append_revision(historical.clone(), reviewed.head()) else {
                return self;
            };
            reviewed = next;
        }
        if super::change_hash::draft_hash(&reviewed).ok() != Some(report.digest()) {
            return self;
        }
        if let Some(schedule) = revision
            .scheduled_at()
            .filter(|schedule| schedule.utc() == evidence.scheduled_at)
            && let Ok(zone) = AuditZone::parse(schedule.zone().to_owned())
        {
            evidence.zone = ZoneEvidence::Known(zone);
        }
        self
    }
    /// Reconstruct historical attribution without manufacturing a write-side event.
    /// # Errors
    /// Rejects a non-schedule action, subject or reason.
    pub fn historical_schedule(
        input: &AuditInput,
        evidence: ScheduleEvidence,
    ) -> Result<Self, DomainError> {
        if input.action != Some(AuditAction::Scheduled)
            || !matches!(input.actor, Some(Actor::Admin(_)))
            || !matches!(input.subject, Some(Subject::Change(_)))
            || input.reason != Some(ReasonCode::ChangeScheduled)
        {
            return Err(invalid());
        }
        Ok(Self {
            id: input.id,
            event_key: input.event_key,
            actor: input.actor.ok_or_else(invalid)?,
            action: AuditAction::Scheduled,
            subject: input.subject.ok_or_else(invalid)?,
            occurred_at: input
                .occurred_at
                .ok_or_else(invalid)?
                .to_offset(time::UtcOffset::UTC),
            reason: ReasonCode::ChangeScheduled,
            metadata: AuditMetadata::Schedule(evidence),
        })
    }
}

impl PartialEq<AuditEntry> for AuditReadEntry {
    fn eq(&self, other: &AuditEntry) -> bool {
        self == &Self::from(other.clone())
    }
}
impl PartialEq<AuditReadEntry> for AuditEntry {
    fn eq(&self, other: &AuditReadEntry) -> bool {
        other == self
    }
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

#[cfg(test)]
mod tests {
    use super::{
        Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Executor, Factor, ReasonCode,
        Subject,
    };
    use crate::domain::secrets::SecretBytes;
    use kernel::ids::{AdminId, AuditId, PublicationId};
    use std::str::FromStr;
    use time::OffsetDateTime;

    fn admin(suffix: u8) -> AdminId {
        AdminId::from_str(&format!("019a53a0-0000-7000-8000-{suffix:012}")).unwrap()
    }

    fn fixture() -> AuditInput {
        AuditInput {
            id: AuditId::from_str("019a53a0-0000-7000-8000-000000000010").unwrap(),
            event_key: AuditId::from_str("019a53a0-0000-7000-8000-000000000011").unwrap(),
            actor: Some(Actor::Admin(admin(1))),
            action: Some(AuditAction::SignedIn),
            subject: Some(Subject::Admin(admin(1))),
            occurred_at: Some(OffsetDateTime::UNIX_EPOCH),
            reason: Some(ReasonCode::Authentication),
            metadata: AuditMetadata::Factor(Factor::Passkey),
        }
    }

    #[test]
    fn maintenance_completion_records_only_a_self_attributed_recovery_factor() {
        let completed = AuditInput {
            action: Some(AuditAction::MaintenanceEnrollmentCompleted),
            reason: Some(ReasonCode::AdminRecovery),
            ..fixture()
        };
        assert!(AuditEntry::try_from(completed.clone()).is_ok());
        for invalid in [
            AuditInput {
                actor: Some(Actor::Admin(admin(2))),
                ..completed.clone()
            },
            AuditInput {
                reason: Some(ReasonCode::Authentication),
                ..completed.clone()
            },
            AuditInput {
                metadata: AuditMetadata::None,
                ..completed.clone()
            },
            AuditInput {
                metadata: AuditMetadata::Enrollment {
                    before: crate::domain::admin_state::Eligibility::Deactivated,
                    after: crate::domain::admin_state::Eligibility::Active,
                    factor: Factor::Totp,
                },
                ..completed
            },
        ] {
            assert!(AuditEntry::try_from(invalid).is_err());
        }
    }

    #[test]
    fn restore_enrollment_grant_requires_coordinator_admin_subject_recovery_reason_and_no_metadata()
    {
        let coordinator =
            Actor::RecoveryCoordinator("019a53a0-0000-7000-8000-000000000001".parse().unwrap());
        let grant = AuditInput {
            actor: Some(coordinator),
            action: Some(AuditAction::RestoreEnrollmentGranted),
            reason: Some(ReasonCode::AdminRecovery),
            metadata: AuditMetadata::None,
            ..fixture()
        };
        assert_eq!(
            AuditEntry::try_from(grant.clone()).unwrap().actor(),
            coordinator
        );
        for invalid in [
            AuditInput {
                actor: fixture().actor,
                ..grant.clone()
            },
            AuditInput {
                subject: Some(Subject::Publication(
                    "019a53a0-0000-7000-8000-000000000002".parse().unwrap(),
                )),
                ..grant.clone()
            },
            AuditInput {
                reason: fixture().reason,
                ..grant.clone()
            },
            AuditInput {
                metadata: fixture().metadata,
                ..grant.clone()
            },
            AuditInput {
                action: Some(AuditAction::Recovered),
                metadata: AuditMetadata::Eligibility {
                    before: true,
                    after: false,
                },
                ..grant
            },
        ] {
            assert!(AuditEntry::try_from(invalid).is_err());
        }
    }

    #[test]
    fn scheduled_write_requires_valid_zone_and_cannot_encode_unavailable_history() {
        for zone in ["", "Unknown", "europe/berlin", "Factory"] {
            let mut input = fixture();
            input.action = Some(AuditAction::Scheduled);
            input.subject = Some(Subject::Change(
                "019a53a0-0000-7000-8000-000000000030".parse().unwrap(),
            ));
            input.reason = Some(ReasonCode::ChangeScheduled);
            input.metadata = AuditMetadata::Schedule(super::ScheduleMetadata::new(
                "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
                "019a53a0-0000-7000-8000-000000000032".parse().unwrap(),
                crate::domain::scheduled_time::ScheduledTime::authorized_execution(
                    OffsetDateTime::UNIX_EPOCH,
                    zone.into(),
                ),
            ));
            assert!(
                AuditEntry::try_from(input).is_err(),
                "invalid write zone {zone:?}"
            );
        }
    }

    #[test]
    fn audit_excludes_authentication_secrets_and_private_data() {
        let entry = AuditEntry::try_from(fixture()).unwrap();
        assert_eq!(entry.actor(), Actor::Admin(admin(1)));
        assert_eq!(entry.action(), AuditAction::SignedIn);
        assert_eq!(entry.subject(), Subject::Admin(admin(1)));
        assert_eq!(entry.occurred_at(), OffsetDateTime::UNIX_EPOCH);
        assert_eq!(entry.reason(), ReasonCode::Authentication);
        assert_eq!(entry.metadata(), &AuditMetadata::Factor(Factor::Passkey));
        assert_eq!(entry.id(), fixture().id);
        assert_eq!(entry.event_key(), fixture().event_key);

        let mut recovery = fixture();
        recovery.action = Some(AuditAction::Recovered);
        recovery.subject = Some(Subject::Admin(admin(2)));
        recovery.reason = Some(ReasonCode::AdminRecovery);
        recovery.metadata = AuditMetadata::Eligibility {
            before: true,
            after: false,
        };
        assert_eq!(
            AuditEntry::try_from(recovery).unwrap().metadata(),
            &AuditMetadata::Eligibility {
                before: true,
                after: false
            }
        );

        assert_required_fields();
        assert_scheduled_attribution();
        assert_secret_canaries();
    }

    fn assert_required_fields() {
        for missing in 0..6 {
            let mut input = fixture();
            match missing {
                0 => input.actor = None,
                1 => input.action = None,
                2 => input.subject = None,
                3 => input.occurred_at = None,
                4 => input.reason = None,
                5 => input.metadata = AuditMetadata::None,
                _ => unreachable!(),
            }
            assert!(AuditEntry::try_from(input).is_err());
        }
        for reason in [ReasonCode::Authentication, ReasonCode::AdminRevoked] {
            assert!(!reason.message_key().is_empty());
            assert_eq!(ReasonCode::from_str(reason.as_str()), Ok(reason));
        }
        for text in [
            "",
            "arbitrary operator text",
            "phone=private-canary",
            "secret=123456",
        ] {
            assert!(ReasonCode::from_str(text).is_err());
        }
    }

    fn assert_scheduled_attribution() {
        let scheduler = admin(1);
        let approver = admin(2);
        let publication = PublicationId::from_str("019a53a0-0000-7000-8000-000000000020").unwrap();
        for action in [AuditAction::Published, AuditAction::ScheduledCancelled] {
            let mut input = fixture();
            input.action = Some(action);
            input.subject = Some(Subject::Publication(publication));
            input.reason = Some(if action == AuditAction::ScheduledCancelled {
                ReasonCode::AdminRevoked
            } else {
                ReasonCode::ScheduledPublication
            });
            input.metadata = AuditMetadata::scheduled(
                scheduler,
                approver,
                OffsetDateTime::UNIX_EPOCH,
                OffsetDateTime::UNIX_EPOCH,
            );
            let entry = AuditEntry::try_from(input.clone()).unwrap();
            assert_eq!(entry.actor(), Actor::Admin(scheduler));
            assert_eq!(entry.metadata().executor(), Some(Executor::SystemWorker));
            assert_eq!(entry.metadata().approver(), Some(approver));
            assert!(format!("{entry:?}").contains("SystemWorker"));
            input.actor = Some(Actor::Admin(admin(3)));
            assert!(AuditEntry::try_from(input).is_err());
        }
        let mut input = fixture();
        input.action = Some(AuditAction::ScheduledCancelled);
        assert!(AuditEntry::try_from(input).is_err());
        assert!(AuditMetadata::from_fields(&[("executed_by", "client-admin")]).is_err());
    }

    fn assert_secret_canaries() {
        for canary in [
            "phone-private-canary",
            "otp-private-canary",
            "key-private-canary",
            "photo-private-canary",
            "payment-private-canary",
            "totp-secret-canary",
            "otpauth://totp/provisioning-qr-canary",
        ] {
            let secret = SecretBytes::new(canary.as_bytes().to_vec());
            assert_eq!(secret.expose(), canary.as_bytes());
            assert!(!format!("{secret:?}").contains(canary));
            for key in [
                "before", "after", "phone", "otp", "key", "photo", "payment", "qr",
            ] {
                let error = AuditMetadata::from_fields(&[(key, canary)]).unwrap_err();
                assert!(!format!("{error:?} {error}").contains(canary));
            }
            assert!(ReasonCode::from_str(canary).is_err());
        }
        assert_eq!(
            AuditMetadata::from_fields(&[("factor", "passkey")]).unwrap(),
            AuditMetadata::Factor(Factor::Passkey)
        );
        assert!(AuditMetadata::from_fields(&[("factor", "secret-canary")]).is_err());
        assert!(AuditMetadata::from_fields(&[("factor", "passkey"), ("factor", "totp")]).is_err());
    }
}
