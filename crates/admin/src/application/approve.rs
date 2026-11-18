//! Approve an exact preview report for a change draft.
//!
//! Binds the current preview revision, baseline, and canonical impact evidence.
//! No new two-person rule; no TTL based on `assessed_at`.
use crate::{
    domain::{
        audit::{
            Actor, ApprovalMetadata, AuditAction, AuditEntry, AuditInput, AuditMetadata,
            ReasonCode, Subject,
        },
        auth_state::BindingDigest,
        change_approval::Approval,
        change_revision::ChangeRevision,
        flag_readiness::CapabilityEvidenceSource,
    },
    ports::{
        admin_repository::AdminRepository, audit_repository::AuditRepository,
        change_repository::ChangeRepository, flag_repository::FlagRepository,
        session_store::SessionStore, settings_repository::SettingsRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ChangeId, PreviewId},
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct ApproveInput {
    pub actor: BindingDigest,
    pub change: String,
    pub preview: String,
}

pub struct Approve<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub settings: &'a dyn SettingsRepository,
    pub flags: &'a dyn FlagRepository,
    pub changes: &'a dyn ChangeRepository,
    pub audit: &'a dyn AuditRepository,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub capabilities: &'a CapabilityEvidenceSource,
}

impl Approve<'_> {
    /// Approves an exact preview report after re-checking all invariants.
    ///
    /// # Errors
    /// Returns validation, authorisation, conflict, or persistence errors.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(&self, input: ApproveInput) -> Result<Approval, DomainError> {
        let change_id = parse::<ChangeId>(&input.change)?;
        let preview_id = parse::<PreviewId>(&input.preview)?;
        let capabilities = self.capabilities.snapshot();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let session = self
                .sessions
                .lookup(&mut tx, input.actor)
                .await?
                .ok_or_else(denied)?;
            let admin = self
                .admins
                .get(&mut tx, session.admin_id())
                .await?
                .ok_or_else(denied)?;
            let now = self.clock.now().await?;
            session.check_access(&admin, now)?;

            // Lock the draft and verify it exists.
            let draft = self
                .changes
                .draft(&mut tx, change_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            // Verify the preview report exists and belongs to this change.
            let report = self
                .changes
                .preview(&mut tx, preview_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            // The preview must be for the current head revision.
            if draft.head() != Some(report.revision_id())
                || draft.current().map(ChangeRevision::id) != Some(report.revision_id())
            {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }

            // The preview must match the draft's change identity.
            if report.change_id() != change_id {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }

            // Verify baseline is still current.
            match draft.subject() {
                crate::domain::change_revision::ChangeSubject::Setting(key) => {
                    let record = self
                        .settings
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    if record.version().version() != draft.baseline_version() {
                        return Err(DomainError::conflict(ErrorCode::StaleRevision));
                    }
                }
                crate::domain::change_revision::ChangeSubject::Flag(key) => {
                    let record = self
                        .flags
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    if record.version().version() != draft.baseline_version() {
                        return Err(DomainError::conflict(ErrorCode::StaleRevision));
                    }
                }
            }

            // Check that the report has known evidence (not unavailable).
            if report
                .evidence()
                .iter()
                .any(crate::domain::change_preview::PopulationEvidence::is_unavailable)
            {
                return Err(DomainError::validation(ErrorCode::InvalidValue));
            }

            // Enablement needs Ready evidence both in the reviewed report and now.
            if matches!(
                draft.subject(),
                crate::domain::change_revision::ChangeSubject::Flag(_)
            ) && draft.current().map(ChangeRevision::value)
                == Some(crate::domain::change_revision::ChangeValue::Boolean(true))
            {
                let ready = Some(crate::domain::flag_readiness::ReadinessStatus::Ready);
                let current = capabilities.current_report(&draft, &report, now)?;
                if report.readiness() != ready || current.readiness() != ready {
                    return Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable));
                }
                if !report.matches_review(&current) {
                    return Err(DomainError::conflict(ErrorCode::StaleRevision));
                }
            }

            let approval_id = self.ids.next_approval_id().await?;
            let approval = Approval::new(approval_id, admin.id(), &report, now)?;
            self.changes
                .save_approval(&mut tx, approval.clone())
                .await?;

            let audit_id = self.ids.next_audit_id().await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: audit_id,
                        event_key: audit_id,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::Approved),
                        subject: Some(Subject::Change(change_id)),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::ChangeApproval),
                        metadata: AuditMetadata::Approval(ApprovalMetadata::new(
                            report.revision_id(),
                            draft.baseline_version(),
                            report.id(),
                        )),
                    })?,
                )
                .await?;

            Ok(approval)
        }
        .await;
        match result {
            Ok(output) => {
                self.uow.commit(tx).await?;
                Ok(output)
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }
}

fn parse<T: std::str::FromStr>(value: &str) -> Result<T, DomainError> {
    value.parse().map_err(|_| invalid())
}
const fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}
fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}
