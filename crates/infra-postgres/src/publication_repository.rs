//! PostgreSQL publication request persistence, conditional state transitions,
//! and bounded due-candidate selection.

use std::str::FromStr;

use admin::{
    domain::{
        admin_state::SecurityEpoch,
        change_revision::ChangeSubject,
        flag::FlagKey,
        publication::{
            PublicationBlockedReason, PublicationCancellationReason, PublicationRequest,
            PublicationState,
        },
        settings::SettingKey,
    },
    ports::publication_repository::{
        DuePublicationsQuery, ExpectedPublicationState, PublicationRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    ports::unit_of_work::TxHandle,
};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{error::map_sql, unit_of_work::PostgresUnitOfWork};

#[derive(Clone, Debug)]
pub struct PostgresPublicationRepository {
    uow: PostgresUnitOfWork,
}

impl PostgresPublicationRepository {
    #[must_use]
    pub const fn new(uow: PostgresUnitOfWork) -> Self {
        Self { uow }
    }
}

const fn corrupt() -> DomainError {
    DomainError::unavailable(ErrorCode::PrerequisiteUnavailable)
}

fn state_str(state: PublicationState) -> &'static str {
    match state {
        PublicationState::Pending => "pending",
        PublicationState::Blocked => "blocked",
        PublicationState::Cancelled => "cancelled",
        PublicationState::Completed => "completed",
    }
}

fn parse_state(s: &str) -> Result<PublicationState, DomainError> {
    match s {
        "pending" => Ok(PublicationState::Pending),
        "blocked" => Ok(PublicationState::Blocked),
        "cancelled" => Ok(PublicationState::Cancelled),
        "completed" => Ok(PublicationState::Completed),
        _ => Err(corrupt()),
    }
}

fn subject_columns(
    subject: ChangeSubject,
    baseline: VersionId,
) -> (
    Option<&'static str>,
    Option<&'static str>,
    Option<Uuid>,
    Option<Uuid>,
) {
    match subject {
        ChangeSubject::Setting(key) => (Some(key.as_str()), None, Some(baseline.as_uuid()), None),
        ChangeSubject::Flag(key) => (None, Some(key.as_str()), None, Some(baseline.as_uuid())),
    }
}

fn decode_subject(
    setting_key: Option<&str>,
    flag_key: Option<&str>,
) -> Result<ChangeSubject, DomainError> {
    let setting = setting_key.map(SettingKey::from_str).transpose()?;
    let flag = flag_key.map(FlagKey::from_str).transpose()?;
    ChangeSubject::new(setting, flag)
}

fn decode_baseline(
    subject: ChangeSubject,
    setting_version: Option<Uuid>,
    flag_version: Option<Uuid>,
) -> Result<VersionId, DomainError> {
    match subject {
        ChangeSubject::Setting(_) => setting_version
            .map(|u| VersionId::try_new(u).unwrap())
            .ok_or_else(corrupt),
        ChangeSubject::Flag(_) => flag_version
            .map(|u| VersionId::try_new(u).unwrap())
            .ok_or_else(corrupt),
    }
}

struct PublicationRow {
    id: Uuid,
    change_id: Uuid,
    revision_id: Uuid,
    preview_id: Uuid,
    setting_key: Option<String>,
    flag_key: Option<String>,
    baseline_setting_version: Option<Uuid>,
    baseline_flag_version: Option<Uuid>,
    approval_id: Uuid,
    approver_id: Uuid,
    scheduled_at: OffsetDateTime,
    zone: String,
    state: String,
    scheduling_admin_id: Uuid,
    scheduling_security_epoch: i64,
    blocked_reason: Option<String>,
    cancelled_reason: Option<String>,
    cancelled_at: Option<OffsetDateTime>,
    completed_version_id: Option<Uuid>,
    completed_at: Option<OffsetDateTime>,
    reschedules_publication_id: Option<Uuid>,
    urgent: bool,
}

impl PublicationRow {
    fn into_request(self) -> Result<PublicationRequest, DomainError> {
        let subject = decode_subject(self.setting_key.as_deref(), self.flag_key.as_deref())?;
        let baseline = decode_baseline(
            subject,
            self.baseline_setting_version,
            self.baseline_flag_version,
        )?;
        let state = parse_state(&self.state)?;
        let blocked_reason = self
            .blocked_reason
            .as_deref()
            .map(PublicationBlockedReason::from_str)
            .transpose()?;
        let cancellation_reason = self
            .cancelled_reason
            .as_deref()
            .map(PublicationCancellationReason::from_str)
            .transpose()?;
        Ok(PublicationRequest::from_stored(
            PublicationId::try_new(self.id).map_err(|_| corrupt())?,
            ChangeId::try_new(self.change_id).map_err(|_| corrupt())?,
            subject,
            RevisionId::try_new(self.revision_id).map_err(|_| corrupt())?,
            PreviewId::try_new(self.preview_id).map_err(|_| corrupt())?,
            ApprovalId::try_new(self.approval_id).map_err(|_| corrupt())?,
            baseline,
            self.scheduled_at,
            self.zone,
            AdminId::try_new(self.scheduling_admin_id).map_err(|_| corrupt())?,
            SecurityEpoch::new(
                u64::try_from(self.scheduling_security_epoch).map_err(|_| corrupt())?,
            ),
            AdminId::try_new(self.approver_id).map_err(|_| corrupt())?,
            self.reschedules_publication_id
                .map(|u| PublicationId::try_new(u).map_err(|_| corrupt()))
                .transpose()?,
            self.urgent,
            state,
            blocked_reason,
            cancellation_reason,
            self.cancelled_at,
            self.completed_version_id
                .map(|u| VersionId::try_new(u).map_err(|_| corrupt()))
                .transpose()?,
            self.completed_at,
        ))
    }
}

async fn fetch_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<PublicationRow>, DomainError> {
    sqlx::query_as!(
        PublicationRow,
        "SELECT id, change_id, revision_id, preview_id, setting_key, flag_key,
                baseline_setting_version, baseline_flag_version,
                approval_id, approver_id, scheduled_at, zone, state,
                scheduling_admin_id, scheduling_security_epoch,
                blocked_reason, cancelled_reason, cancelled_at,
                completed_version_id, completed_at, reschedules_publication_id, urgent
         FROM publication_requests WHERE id = $1",
        id
    )
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sql(&e))
}

async fn fetch_by_id_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<PublicationRow>, DomainError> {
    sqlx::query_as!(
        PublicationRow,
        "SELECT id, change_id, revision_id, preview_id, setting_key, flag_key,
                baseline_setting_version, baseline_flag_version,
                approval_id, approver_id, scheduled_at, zone, state,
                scheduling_admin_id, scheduling_security_epoch,
                blocked_reason, cancelled_reason, cancelled_at,
                completed_version_id, completed_at, reschedules_publication_id, urgent
         FROM publication_requests WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_optional(conn)
    .await
    .map_err(|e| map_sql(&e))
}

#[async_trait::async_trait]
impl PublicationRepository for PostgresPublicationRepository {
    async fn request_or_retry(
        &self,
        tx: &mut TxHandle,
        request: PublicationRequest,
    ) -> Result<PublicationRequest, DomainError> {
        let conn = self.uow.writable_connection(tx)?;
        let (setting_key, flag_key, baseline_setting, baseline_flag) =
            subject_columns(request.subject(), request.baseline_version_id());

        // Try to find existing by ID.
        let existing = fetch_by_id(conn, request.id().as_uuid()).await?;

        if let Some(row) = existing {
            let stored = row.into_request()?;
            if stored.change_id() != request.change_id()
                || stored.subject() != request.subject()
                || stored.revision_id() != request.revision_id()
                || stored.preview_id() != request.preview_id()
                || stored.approval_id() != request.approval_id()
                || stored.baseline_version_id() != request.baseline_version_id()
                || stored.scheduled_at() != request.scheduled_at()
                || stored.zone() != request.zone()
                || stored.scheduling_admin_id() != request.scheduling_admin_id()
                || stored.scheduling_security_epoch() != request.scheduling_security_epoch()
                || stored.approver_id() != request.approver_id()
                || stored.reschedules_publication_id() != request.reschedules_publication_id()
                || stored.is_urgent() != request.is_urgent()
            {
                return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
            }
            return match stored.state() {
                PublicationState::Completed
                | PublicationState::Cancelled
                | PublicationState::Pending => Ok(stored),
                PublicationState::Blocked => {
                    let mut reopened = stored;
                    reopened.reopen_for_retry()?;
                    let conn = self.uow.writable_connection(tx)?;
                    sqlx::query!(
                        "UPDATE publication_requests SET state = 'pending', blocked_reason = NULL WHERE id = $1 AND state = 'blocked'",
                        request.id().as_uuid()
                    )
                    .execute(conn)
                    .await
                    .map_err(|e| map_sql(&e))?;
                    Ok(reopened)
                }
            };
        }

        // Check unique approval conflict.
        let conn = self.uow.writable_connection(tx)?;
        let by_approval = sqlx::query_as!(
            PublicationRow,
            "SELECT id, change_id, revision_id, preview_id, setting_key, flag_key,
                    baseline_setting_version, baseline_flag_version,
                    approval_id, approver_id, scheduled_at, zone, state,
                    scheduling_admin_id, scheduling_security_epoch,
                    blocked_reason, cancelled_reason, cancelled_at,
                    completed_version_id, completed_at, reschedules_publication_id, urgent
             FROM publication_requests WHERE approval_id = $1",
            request.approval_id().as_uuid()
        )
        .fetch_optional(conn)
        .await
        .map_err(|e| map_sql(&e))?;
        if by_approval.is_some() {
            return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
        }

        // Insert new.
        let scheduling_security_epoch = i64::try_from(request.scheduling_security_epoch().value())
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        let conn = self.uow.writable_connection(tx)?;
        sqlx::query!(
            "INSERT INTO publication_requests (
                id, change_id, revision_id, preview_id, setting_key, flag_key,
                baseline_setting_version, baseline_flag_version,
                approval_id, approver_id, scheduled_at, zone, state,
                scheduling_admin_id, scheduling_security_epoch,
                blocked_reason, cancelled_reason, cancelled_at,
                completed_version_id, completed_at, reschedules_publication_id, urgent
            ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22)",
            request.id().as_uuid(),
            request.change_id().as_uuid(),
            request.revision_id().as_uuid(),
            request.preview_id().as_uuid(),
            setting_key,
            flag_key,
            baseline_setting,
            baseline_flag,
            request.approval_id().as_uuid(),
            request.approver_id().as_uuid(),
            request.scheduled_at(),
            request.zone(),
            state_str(request.state()),
            request.scheduling_admin_id().as_uuid(),
            scheduling_security_epoch,
            request.blocked_reason().map(PublicationBlockedReason::as_str),
            request
                .cancellation_reason()
                .map(PublicationCancellationReason::as_str),
            request.cancelled_at(),
            request.completed_version_id().map(VersionId::as_uuid),
            request.completed_at(),
            request.reschedules_publication_id().map(PublicationId::as_uuid),
            request.is_urgent(),
        )
        .execute(conn)
        .await
        .map_err(|e| map_sql(&e))?;

        Ok(request)
    }

    async fn get(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError> {
        let conn = self.uow.readable_connection(tx)?;
        let row = fetch_by_id(conn, id.as_uuid()).await?;
        row.map(PublicationRow::into_request).transpose()
    }

    async fn for_change(
        &self,
        tx: &mut TxHandle,
        change_id: ChangeId,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        let conn = self.uow.readable_connection(tx)?;
        let rows = sqlx::query_as!(
            PublicationRow,
            "SELECT id, change_id, revision_id, preview_id, setting_key, flag_key,
                    baseline_setting_version, baseline_flag_version,
                    approval_id, approver_id, scheduled_at, zone, state,
                    scheduling_admin_id, scheduling_security_epoch,
                    blocked_reason, cancelled_reason, cancelled_at,
                    completed_version_id, completed_at, reschedules_publication_id, urgent
             FROM publication_requests WHERE change_id = $1 ORDER BY scheduled_at, id",
            change_id.as_uuid()
        )
        .fetch_all(conn)
        .await
        .map_err(|e| map_sql(&e))?;
        rows.into_iter().map(PublicationRow::into_request).collect()
    }

    async fn due_candidates(
        &self,
        tx: &mut TxHandle,
        query: DuePublicationsQuery,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        let conn = self.uow.readable_connection(tx)?;
        let rows = sqlx::query_as!(
            PublicationRow,
            "SELECT id, change_id, revision_id, preview_id, setting_key, flag_key,
                    baseline_setting_version, baseline_flag_version,
                    approval_id, approver_id, scheduled_at, zone, state,
                    scheduling_admin_id, scheduling_security_epoch,
                    blocked_reason, cancelled_reason, cancelled_at,
                    completed_version_id, completed_at, reschedules_publication_id, urgent
             FROM publication_requests WHERE state IN ('pending', 'blocked') AND scheduled_at <= $1 ORDER BY scheduled_at, id LIMIT $2",
            query.now(),
            i64::from(query.limit()),
        )
        .fetch_all(conn)
        .await
        .map_err(|e| map_sql(&e))?;
        rows.into_iter().map(PublicationRow::into_request).collect()
    }

    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError> {
        let conn = self.uow.writable_connection(tx)?;
        let row = fetch_by_id_for_update(conn, id.as_uuid()).await?;
        row.map(PublicationRow::into_request).transpose()
    }

    async fn complete(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        completed_version_id: VersionId,
        completed_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError> {
        let conn = self.uow.writable_connection(tx)?;
        let result = sqlx::query!(
            "UPDATE publication_requests SET state = 'completed', completed_version_id = $1, completed_at = $2, blocked_reason = NULL WHERE id = $3 AND state = $4",
            completed_version_id.as_uuid(),
            completed_at,
            expected.publication_id.as_uuid(),
            state_str(expected.expected_state),
        )
        .execute(conn)
        .await
        .map_err(|e| map_sql(&e))?;

        if result.rows_affected() == 0 {
            let conn = self.uow.writable_connection(tx)?;
            let row = fetch_by_id(conn, expected.publication_id.as_uuid()).await?;
            if let Some(row) = row {
                let stored = row.into_request()?;
                if stored.state() == PublicationState::Completed
                    && stored.completed_version_id() == Some(completed_version_id)
                    && stored.completed_at() == Some(completed_at)
                {
                    return Ok(stored);
                }
            }
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        let conn = self.uow.writable_connection(tx)?;
        let row = fetch_by_id(conn, expected.publication_id.as_uuid()).await?;
        row.ok_or_else(corrupt)?.into_request()
    }

    async fn block(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationBlockedReason,
    ) -> Result<PublicationRequest, DomainError> {
        let conn = self.uow.writable_connection(tx)?;
        let result = sqlx::query!(
            "UPDATE publication_requests SET state = 'blocked', blocked_reason = $1 WHERE id = $2 AND state = $3",
            reason.as_str(),
            expected.publication_id.as_uuid(),
            state_str(expected.expected_state),
        )
        .execute(conn)
        .await
        .map_err(|e| map_sql(&e))?;

        if result.rows_affected() == 0 {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        let conn = self.uow.writable_connection(tx)?;
        let row = fetch_by_id(conn, expected.publication_id.as_uuid()).await?;
        row.ok_or_else(corrupt)?.into_request()
    }

    async fn cancel(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationCancellationReason,
        cancelled_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError> {
        let conn = self.uow.writable_connection(tx)?;
        let result = sqlx::query!(
            "UPDATE publication_requests SET state = 'cancelled', cancelled_reason = $1, cancelled_at = $2, blocked_reason = NULL WHERE id = $3 AND state = $4",
            reason.as_str(),
            cancelled_at,
            expected.publication_id.as_uuid(),
            state_str(expected.expected_state),
        )
        .execute(conn)
        .await
        .map_err(|e| map_sql(&e))?;

        if result.rows_affected() == 0 {
            let conn = self.uow.writable_connection(tx)?;
            let row = fetch_by_id(conn, expected.publication_id.as_uuid()).await?;
            if let Some(row) = row {
                let stored = row.into_request()?;
                if stored.state() == PublicationState::Cancelled
                    && stored.cancellation_reason() == Some(reason)
                    && stored.cancelled_at() == Some(cancelled_at)
                {
                    return Ok(stored);
                }
            }
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }

        let conn = self.uow.writable_connection(tx)?;
        let row = fetch_by_id(conn, expected.publication_id.as_uuid()).await?;
        row.ok_or_else(corrupt)?.into_request()
    }
}
