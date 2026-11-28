//! Rollback a subject to a historical version by creating a new attributed draft.
//!
//! Rollback NEVER deletes or rewrites history. It reads the exact historical
//! version, constructs a new draft with the historical value, and requires
//! the ordinary review/approval/publish flow to go live.
use crate::{
    domain::{
        audit::{
            Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode,
            RollbackMetadata, Subject,
        },
        auth_state::BindingDigest,
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        settings::SettingValue,
    },
    ports::{
        admin_repository::AdminRepository, audit_repository::AuditRepository,
        change_repository::ChangeRepository, flag_repository::FlagRepository,
        session_store::SessionStore, settings_repository::SettingsRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::VersionId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct RollbackInput {
    pub actor: BindingDigest,
    /// Stable across resubmission of the same rollback form.
    pub operation: kernel::ids::ChangeId,
    /// The subject to roll back (e.g. "`setting:upload_max_mb`" or "`flag:partner_widget_api`").
    pub subject: String,
    /// The exact historical version to restore.
    pub historical_version: String,
}

pub struct Rollback<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub settings: &'a dyn SettingsRepository,
    pub flags: &'a dyn FlagRepository,
    pub changes: &'a dyn ChangeRepository,
    pub audit: &'a dyn AuditRepository,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
}

impl Rollback<'_> {
    /// Creates a new draft with the historical version's value.
    ///
    /// # Errors
    /// Returns validation, authorisation, conflict, or persistence errors.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(&self, input: RollbackInput) -> Result<ChangeDraft, DomainError> {
        let historical_version_id = parse::<VersionId>(&input.historical_version)?;
        let now = self.clock.now().await?;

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

            // Parse subject and read the exact historical version.
            let (subject, historical_value, baseline_version) =
                if let Some(key_str) = input.subject.strip_prefix("setting:") {
                    let key = parse_setting_key(key_str)?;
                    let version = self
                        .settings
                        .version(&mut tx, key, historical_version_id)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    let live = self
                        .settings
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    let value = match version.value() {
                        SettingValue::Number(n) => ChangeValue::Number(
                            u32::try_from(*n)
                                .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
                        ),
                        SettingValue::Boolean(b) => ChangeValue::Boolean(*b),
                        SettingValue::Formats(f) => ChangeValue::Formats(*f),
                    };
                    (ChangeSubject::Setting(key), value, live.version().version())
                } else if let Some(key_str) = input.subject.strip_prefix("flag:") {
                    let key = parse_flag_key(key_str)?;
                    let version = self
                        .flags
                        .version(&mut tx, key, historical_version_id)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    let live = self
                        .flags
                        .get(&mut tx, key)
                        .await?
                        .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;
                    (
                        ChangeSubject::Flag(key),
                        ChangeValue::Boolean(version.value()),
                        live.version().version(),
                    )
                } else {
                    return Err(DomainError::validation(ErrorCode::InvalidValue));
                };

            // Create a new attributed draft with the historical value.
            let change_id = input.operation;
            let revision_id = self.ids.next_revision_id().await?;
            let draft = ChangeDraft::new(change_id, subject, baseline_version, admin.id())
                .append_revision(
                    ChangeRevision::new(
                        revision_id,
                        change_id,
                        1,
                        historical_value,
                        None,
                        admin.id(),
                        now,
                    ),
                    None,
                )?;

            self.changes.create_draft(&mut tx, draft.clone()).await?;

            // Audit: rollback created.
            let audit_id = self.ids.next_audit_id().await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: audit_id,
                        event_key: audit_id,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::RollbackCreated),
                        subject: Some(Subject::Change(change_id)),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::RollbackCreated),
                        metadata: AuditMetadata::Rollback(RollbackMetadata::new(
                            historical_version_id,
                            revision_id,
                            baseline_version,
                        )),
                    })?,
                )
                .await?;

            Ok(draft)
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

fn parse_setting_key(value: &str) -> Result<crate::domain::settings::SettingKey, DomainError> {
    value
        .parse()
        .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))
}

fn parse_flag_key(value: &str) -> Result<crate::domain::flag::FlagKey, DomainError> {
    value
        .parse()
        .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))
}
