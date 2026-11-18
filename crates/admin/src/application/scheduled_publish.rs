//! Execute a scheduled publication request.
//!
//! Re-reads and locks the scheduling admin, revalidates the security epoch,
//! checks all prerequisites, and either publishes, blocks, or cancels.
//! Uses the documented lock order: scheduling admin → draft head → publication request → subject.
use crate::{
    domain::{
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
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
        publication_repository::{
            DuePublicationsQuery, ExpectedPublicationState, PublicationRepository,
        },
        settings_repository::SettingsRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::PublicationId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

pub struct ScheduledPublish<'a> {
    pub uow: &'a dyn UnitOfWork,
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

impl ScheduledPublish<'_> {
    /// Reads one bounded page of durable due work without claiming ownership.
    ///
    /// # Errors
    /// Returns clock, transaction, or persistence errors.
    pub async fn due_candidates(&self, limit: u16) -> Result<Vec<PublicationRequest>, DomainError> {
        let now = self.clock.now().await?;
        let query = DuePublicationsQuery::new(now, limit)?;
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let result = self.publications.due_candidates(&mut tx, query).await;
        match result {
            Ok(candidates) => {
                self.uow.commit(tx).await?;
                Ok(candidates)
            }
            Err(error) => {
                let _ = self.uow.rollback(tx).await;
                Err(error)
            }
        }
    }

    /// Executes a scheduled publication by its stable ID.
    ///
    /// # Errors
    /// Returns validation, conflict, or persistence errors.
    /// Cancelled requests return `PermissionDenied`.
    /// Blocked requests return `PrerequisiteUnavailable`.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(
        &self,
        publication_id: PublicationId,
    ) -> Result<PublicationRequest, DomainError> {
        let now = self.clock.now().await?;
        let capabilities = self.capabilities.snapshot();

        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            // 1. Read the publication request first to identify the scheduling admin.
            let request = self
                .publications
                .get(&mut tx, publication_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            if request.state() == PublicationState::Completed {
                return Ok(request);
            }
            if request.state() == PublicationState::Cancelled {
                return Err(DomainError::forbidden(ErrorCode::PermissionDenied));
            }

            // 2. Lock scheduling admin BEFORE draft→request→subject (documented order).
            let scheduler = self
                .admins
                .lock(&mut tx, vec![request.scheduling_admin_id()])
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))?;

            // 3. Lock draft head.
            let draft = self
                .changes
                .draft(&mut tx, request.change_id())
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            // 4. Lock publication request (conditional expected-state).
            let locked = self
                .publications
                .lock(&mut tx, publication_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            // 5. Lock live subject.
            let live_baseline = match draft.subject() {
                ChangeSubject::Setting(key) => {
                    let record = self
                        .settings
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    record.version().version()
                }
                ChangeSubject::Flag(key) => {
                    let record = self
                        .flags
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    record.version().version()
                }
            };

            // Load approval and current preview.
            let approval = self
                .changes
                .approval(&mut tx, locked.approval_id())
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            let head_rev = draft
                .current()
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            let report = self
                .changes
                .latest_preview(&mut tx, request.change_id(), head_rev.id())
                .await?
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            let report = capabilities.current_report(&draft, &report, now)?;

            // Evaluate execution (pure domain logic).
            let decision = locked.evaluate_execution(
                &scheduler,
                &draft,
                &approval,
                &report,
                live_baseline,
                now,
            );

            match decision {
                PublicationDecision::ReadyToPublish {
                    value,
                    scheduled_at,
                    executed_at,
                } => {
                    let expected = ExpectedPublicationState::from_request(&locked);
                    let version_id = self.ids.next_version_id().await?;

                    // Append version + set live.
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
                                    scheduler.id(),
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
                                scheduler.id(),
                                executed_at,
                            );
                            self.flags.append_version(&mut tx, new_version).await?;
                            self.flags
                                .set_live(&mut tx, key, Some(live_baseline), version_id)
                                .await?;
                        }
                    }

                    let completed = self
                        .publications
                        .complete(&mut tx, expected, version_id, executed_at)
                        .await?;

                    // Audit: published by worker on behalf of scheduling admin.
                    let audit_id = self.ids.next_audit_id().await?;
                    self.audit
                        .append(
                            &mut tx,
                            AuditEntry::try_from(AuditInput {
                                id: audit_id,
                                event_key: audit_id,
                                actor: Some(Actor::Admin(scheduler.id())),
                                action: Some(AuditAction::Published),
                                subject: Some(Subject::Publication(publication_id)),
                                occurred_at: Some(executed_at),
                                reason: Some(ReasonCode::ScheduledPublication),
                                metadata: AuditMetadata::scheduled(
                                    scheduler.id(),
                                    locked.approver_id(),
                                    scheduled_at,
                                    executed_at,
                                ),
                            })?,
                        )
                        .await?;

                    Ok(completed)
                }
                PublicationDecision::Blocked(reason) => {
                    let expected = ExpectedPublicationState::from_request(&locked);
                    Ok(self.publications.block(&mut tx, expected, reason).await?)
                }
                PublicationDecision::Cancelled(reason) => {
                    let expected = ExpectedPublicationState::from_request(&locked);
                    let cancelled = self
                        .publications
                        .cancel(&mut tx, expected, reason, now)
                        .await?;

                    // Audit: cancellation with scheduler attribution.
                    let audit_id = self.ids.next_audit_id().await?;
                    self.audit
                        .append(
                            &mut tx,
                            AuditEntry::try_from(AuditInput {
                                id: audit_id,
                                event_key: audit_id,
                                actor: Some(Actor::Admin(scheduler.id())),
                                action: Some(AuditAction::ScheduledCancelled),
                                subject: Some(Subject::Publication(publication_id)),
                                occurred_at: Some(now),
                                reason: Some(ReasonCode::AdminRevoked),
                                metadata: AuditMetadata::scheduled(
                                    scheduler.id(),
                                    locked.approver_id(),
                                    locked.scheduled_at(),
                                    now,
                                ),
                            })?,
                        )
                        .await?;

                    // Cancellation is committed — return the cancelled request.
                    Ok(cancelled)
                }
                PublicationDecision::NotYetDue { .. } => {
                    Err(DomainError::conflict(ErrorCode::StaleRevision))
                }
            }
        }
        .await;
        match result {
            Ok(output) => {
                self.uow.commit(tx).await?;
                if output.state() == PublicationState::Blocked {
                    return Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable));
                }
                Ok(output)
            }
            Err(e) => {
                let _ = self.uow.rollback(tx).await;
                Err(e)
            }
        }
    }
}
