//! Schedule a reviewed change for future publication.
//!
//! Validates exact revision/approval/baseline identity, captures scheduling
//! authority (admin ID + security epoch), and persists a durable pending request.
//! Does NOT execute scheduled work — that is the worker's responsibility.
use crate::{
    domain::{
        audit::{
            Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode,
            ScheduleMetadata, Subject,
        },
        auth_state::BindingDigest,
        change_revision::ChangeSubject,
        flag_readiness::CapabilityEvidenceSource,
        publication::PublicationRequest,
        scheduled_time::ScheduledTime,
    },
    ports::{
        admin_repository::AdminRepository, audit_repository::AuditRepository,
        change_repository::ChangeRepository, flag_repository::FlagRepository,
        publication_repository::PublicationRepository, session_store::SessionStore,
        settings_repository::SettingsRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ApprovalId, ChangeId, PublicationId},
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct SchedulePublishInput {
    pub actor: BindingDigest,
    pub change: String,
    pub approval: String,
    /// Console local date+time string (e.g. "2026-03-01T14:30").
    pub local_time: String,
    /// IANA display timezone (defaults to Asia/Tehran).
    pub zone: Option<String>,
    /// If rescheduling a cancelled request, the original publication ID.
    pub reschedules: Option<String>,
}

pub struct SchedulePublish<'a> {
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

impl SchedulePublish<'_> {
    /// Creates a scheduled publication request.
    ///
    /// # Errors
    /// Returns validation, authorisation, conflict, or persistence errors.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(
        &self,
        input: SchedulePublishInput,
    ) -> Result<PublicationRequest, DomainError> {
        let change_id = parse::<ChangeId>(&input.change)?;
        let approval_id = parse::<ApprovalId>(&input.approval)?;
        let now = self.clock.now().await?;

        // Parse scheduled time with explicit clock boundary (T282 rules).
        let schedule = ScheduledTime::from_console(&input.local_time, input.zone.as_deref(), now)?;

        let reschedules_id = input
            .reschedules
            .as_deref()
            .map(parse::<PublicationId>)
            .transpose()?;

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
            session.check_access(&admin, now)?;

            // Lock draft head → verify exact identity.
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

            // Verify baseline is still current.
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

            // Get current preview for the head revision.
            let head_rev = draft
                .current()
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            let report = self
                .changes
                .latest_preview(&mut tx, change_id, head_rev.id())
                .await?
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            let report = capabilities.current_report(&draft, &report, now)?;

            // Load cancelled predecessor if rescheduling.
            let reschedules = if let Some(prev_id) = reschedules_id {
                let prev = self
                    .publications
                    .get(&mut tx, prev_id)
                    .await?
                    .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                Some(prev)
            } else {
                None
            };

            // Create the scheduled publication request (pure domain validation).
            let publication_id = self.ids.next_publication_id().await?;
            let request = PublicationRequest::new_scheduled(
                publication_id,
                &admin,
                &draft,
                &approval,
                &report,
                live_baseline,
                &schedule,
                reschedules.as_ref(),
            )?;

            // Persist idempotently.
            let stored = self.publications.request_or_retry(&mut tx, request).await?;

            // Audit: schedule creation.
            let audit_id = self.ids.next_audit_id().await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: audit_id,
                        event_key: audit_id,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::Scheduled),
                        subject: Some(Subject::Change(change_id)),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::ChangeScheduled),
                        metadata: AuditMetadata::Schedule(ScheduleMetadata::new(
                            head_rev.id(),
                            approval_id,
                            schedule.clone(),
                        )),
                    })?,
                )
                .await?;

            Ok(stored)
        }
        .await;
        match result {
            Ok(output) => {
                self.uow.commit(tx).await?;
                Ok(output)
            }
            Err(e) => {
                let _ = self.uow.rollback(tx).await;
                Err(e)
            }
        }
    }
}

fn denied() -> DomainError {
    DomainError::forbidden(ErrorCode::PermissionDenied)
}

fn parse<T: std::str::FromStr>(value: &str) -> Result<T, DomainError> {
    value
        .parse()
        .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))
}
