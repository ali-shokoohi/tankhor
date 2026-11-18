//! Immediate publication of an approved change.
//!
//! Re-checks all invariants, uses short transactions with documented lock order,
//! and produces exactly one version/pointer/result/audit effect.
use crate::{
    domain::{
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
        auth_state::BindingDigest,
        change_revision::{ChangeSubject, ChangeValue},
        flag_readiness::CapabilityEvidenceSource,
        publication::{PublicationDecision, PublicationRequest, PublicationState},
        settings::SettingValue,
    },
    ports::{
        admin_repository::AdminRepository,
        audit_repository::AuditRepository,
        change_repository::ChangeRepository,
        flag_repository::FlagRepository,
        publication_repository::{ExpectedPublicationState, PublicationRepository},
        session_store::SessionStore,
        settings_repository::SettingsRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ApprovalId, ChangeId},
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct PublishInput {
    pub actor: BindingDigest,
    pub change: String,
    pub approval: String,
    pub urgent: bool,
}

pub struct Publish<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub settings: &'a dyn SettingsRepository,
    pub flags: &'a dyn FlagRepository,
    pub changes: &'a dyn ChangeRepository,
    pub publications: &'a dyn PublicationRepository,
    pub audit: &'a dyn AuditRepository,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub capabilities: &'a CapabilityEvidenceSource,
}

impl Publish<'_> {
    /// Publishes an approved change immediately after re-checking all invariants.
    ///
    /// # Errors
    /// Returns validation, authorisation, conflict, or persistence errors.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(&self, input: PublishInput) -> Result<PublicationRequest, DomainError> {
        let change_id = parse::<ChangeId>(&input.change)?;
        let approval_id = parse::<ApprovalId>(&input.approval)?;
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

            // Lock draft head → publication request → subject (documented order).
            let draft = self
                .changes
                .draft(&mut tx, change_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            let approval = self
                .changes
                .approval(&mut tx, approval_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            // Check if a completed publication already exists for this approval (idempotent retry).
            let existing = self.publications.for_change(&mut tx, change_id).await?;
            if let Some(completed) = existing.iter().find(|p| {
                p.approval_id() == approval_id
                    && p.state() == crate::domain::publication::PublicationState::Completed
            }) {
                return Ok(completed.clone());
            }

            // Get current live baseline.
            let live_baseline = match draft.subject() {
                ChangeSubject::Setting(key) => {
                    let record = self
                        .settings
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    if record.version().version() != draft.baseline_version() {
                        return Err(DomainError::conflict(ErrorCode::StaleRevision));
                    }
                    record.version().version()
                }
                ChangeSubject::Flag(key) => {
                    let record = self
                        .flags
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    if record.version().version() != draft.baseline_version() {
                        return Err(DomainError::conflict(ErrorCode::StaleRevision));
                    }
                    record.version().version()
                }
            };

            let current_report =
                capabilities.current_report(&draft, approval.approved_report(), now)?;

            // Create the publication request (idempotent via request_or_retry).
            let publication_id = self.ids.next_publication_id().await?;
            let request = PublicationRequest::new_immediate(
                publication_id,
                &admin,
                &draft,
                &approval,
                &current_report,
                live_baseline,
                now,
                input.urgent,
            )?;

            let stored = self.publications.request_or_retry(&mut tx, request).await?;

            // If already completed, return the stored result.
            if stored.state() == crate::domain::publication::PublicationState::Completed {
                return Ok(stored);
            }
            if stored.state() == crate::domain::publication::PublicationState::Cancelled {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }

            // Evaluate execution readiness.
            let decision = stored.evaluate_execution(
                &admin,
                &draft,
                &approval,
                &current_report,
                live_baseline,
                now,
            );

            match decision {
                PublicationDecision::ReadyToPublish {
                    value,
                    scheduled_at,
                    executed_at,
                } => {
                    // Lock the publication for finalization.
                    let locked = self
                        .publications
                        .lock(&mut tx, stored.id())
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

                    let expected = ExpectedPublicationState::from_request(&locked);
                    let version_id = self.ids.next_version_id().await?;

                    // Append the new version to history, then set it live.
                    match draft.subject() {
                        ChangeSubject::Setting(key) => {
                            let setting_value = match value {
                                ChangeValue::Number(n) => SettingValue::Number(i128::from(n)),
                                ChangeValue::Boolean(b) => SettingValue::Boolean(b),
                                ChangeValue::Formats(f) => SettingValue::Formats(f),
                            };
                            let new_version =
                                crate::ports::settings_repository::SettingVersion::new(
                                    version_id,
                                    key,
                                    setting_value,
                                    admin.id(),
                                    executed_at,
                                )?;
                            self.settings.append_version(&mut tx, new_version).await?;
                            self.settings
                                .set_live(&mut tx, key, Some(live_baseline), version_id)
                                .await?;
                        }
                        ChangeSubject::Flag(key) => {
                            let ChangeValue::Boolean(flag_value) = value else {
                                return Err(DomainError::validation(ErrorCode::InvalidValue));
                            };
                            let new_version = crate::ports::flag_repository::FlagVersion::new(
                                version_id,
                                key,
                                flag_value,
                                admin.id(),
                                executed_at,
                            );
                            self.flags.append_version(&mut tx, new_version).await?;
                            self.flags
                                .set_live(&mut tx, key, Some(live_baseline), version_id)
                                .await?;
                        }
                    }

                    // Complete the publication.
                    let completed = self
                        .publications
                        .complete(&mut tx, expected, version_id, executed_at)
                        .await?;

                    // Write audit.
                    let audit_id = self.ids.next_audit_id().await?;
                    self.audit
                        .append(
                            &mut tx,
                            AuditEntry::try_from(AuditInput {
                                id: audit_id,
                                event_key: audit_id,
                                actor: Some(Actor::Admin(admin.id())),
                                action: Some(AuditAction::Published),
                                subject: Some(Subject::Publication(stored.id())),
                                occurred_at: Some(executed_at),
                                reason: Some(ReasonCode::ScheduledPublication),
                                metadata: AuditMetadata::scheduled(
                                    admin.id(),
                                    approval.approver_id(),
                                    scheduled_at,
                                    executed_at,
                                ),
                            })?,
                        )
                        .await?;

                    Ok(completed)
                }
                PublicationDecision::Blocked(reason) => {
                    let expected = ExpectedPublicationState::from_request(&stored);
                    Ok(self.publications.block(&mut tx, expected, reason).await?)
                }
                PublicationDecision::Cancelled(reason) => {
                    let expected = ExpectedPublicationState::from_request(&stored);
                    self.publications
                        .cancel(&mut tx, expected, reason, now)
                        .await?;
                    Err(DomainError::forbidden(ErrorCode::PermissionDenied))
                }
                PublicationDecision::NotYetDue { .. } => {
                    Err(DomainError::conflict(ErrorCode::StaleRevision))
                }
            }
        }
        .await;
        match result {
            Ok(output) => {
                match self.uow.commit(tx).await {
                    Ok(()) if output.state() == PublicationState::Blocked => {
                        Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))
                    }
                    Ok(()) => Ok(output),
                    Err(e) if e.is_unknown_commit() => {
                        // Unknown commit outcome: resolve by stable publication ID.
                        let mut tx2 = self.uow.begin(TransactionMode::ReadOnly).await?;
                        let resolved = self.publications.get(&mut tx2, output.id()).await?;
                        self.uow.rollback(tx2).await?;
                        if let Some(stored) = resolved
                            && stored.state()
                                == crate::domain::publication::PublicationState::Completed
                        {
                            return Ok(stored);
                        }
                        Err(e)
                    }
                    Err(e) => Err(e),
                }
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
