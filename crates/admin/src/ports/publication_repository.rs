//! Durable publication request, due-candidate selection, and conditional state transition port.

use crate::domain::{
    admin_state::SecurityEpoch,
    change_revision::ChangeSubject,
    publication::{
        PublicationBlockedReason, PublicationCancellationReason, PublicationRequest,
        PublicationState,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
    ports::unit_of_work::TxHandle,
};
use std::num::NonZeroU16;
use time::OffsetDateTime;

/// Bounded query for due pending and retryable blocked publication requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuePublicationsQuery {
    now: OffsetDateTime,
    limit: NonZeroU16,
}

impl DuePublicationsQuery {
    /// # Errors
    /// Rejects zero-sized due candidate limits.
    pub fn new(now: OffsetDateTime, limit: u16) -> Result<Self, DomainError> {
        Ok(Self {
            now,
            limit: NonZeroU16::new(limit)
                .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?,
        })
    }

    #[must_use]
    pub const fn now(&self) -> OffsetDateTime {
        self.now
    }

    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit.get()
    }
}

/// Expected pending/retryable state and exact review identity for conditional transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedPublicationState {
    pub publication_id: PublicationId,
    pub change_id: ChangeId,
    pub subject: ChangeSubject,
    pub revision_id: RevisionId,
    pub preview_id: PreviewId,
    pub approval_id: ApprovalId,
    pub baseline_version_id: VersionId,
    pub scheduled_at: OffsetDateTime,
    pub scheduling_admin_id: AdminId,
    pub scheduling_security_epoch: SecurityEpoch,
    pub approver_id: AdminId,
    pub expected_state: PublicationState,
}

impl ExpectedPublicationState {
    #[must_use]
    pub const fn from_request(request: &PublicationRequest) -> Self {
        Self {
            publication_id: request.id(),
            change_id: request.change_id(),
            subject: request.subject(),
            revision_id: request.revision_id(),
            preview_id: request.preview_id(),
            approval_id: request.approval_id(),
            baseline_version_id: request.baseline_version_id(),
            scheduled_at: request.scheduled_at(),
            scheduling_admin_id: request.scheduling_admin_id(),
            scheduling_security_epoch: request.scheduling_security_epoch(),
            approver_id: request.approver_id(),
            expected_state: request.state(),
        }
    }
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait PublicationRepository: Send + Sync {
    async fn request_or_retry(
        &self,
        tx: &mut TxHandle,
        request: PublicationRequest,
    ) -> Result<PublicationRequest, DomainError>;

    async fn get(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError>;

    async fn for_change(
        &self,
        tx: &mut TxHandle,
        change_id: ChangeId,
    ) -> Result<Vec<PublicationRequest>, DomainError>;

    async fn due_candidates(
        &self,
        tx: &mut TxHandle,
        query: DuePublicationsQuery,
    ) -> Result<Vec<PublicationRequest>, DomainError>;

    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError>;

    async fn complete(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        completed_version_id: VersionId,
        completed_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError>;

    async fn block(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationBlockedReason,
    ) -> Result<PublicationRequest, DomainError>;

    async fn cancel(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationCancellationReason,
        cancelled_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::{
        DuePublicationsQuery, ExpectedPublicationState, MockPublicationRepository,
        PublicationRepository,
    };
    use crate::domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::{
            PublicationBlockedReason, PublicationCancellationReason, PublicationRequest,
            PublicationState,
        },
        scheduled_time::ScheduledTime,
        settings::SettingKey,
    };
    use kernel::{
        error::{DomainError, ErrorCode},
        ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId},
        ports::unit_of_work::{StoreId, TransactionMode, TxHandle},
    };
    use std::str::FromStr;
    use time::macros::datetime;

    fn id<T: FromStr>(n: u16) -> T {
        format!("019a53a0-7000-7000-8000-{n:012x}")
            .parse()
            .ok()
            .unwrap()
    }

    fn sample_request(pub_n: u16, prev: Option<&PublicationRequest>) -> PublicationRequest {
        let now = datetime!(2026-01-01 01:00 UTC);
        let schedule =
            ScheduledTime::from_console("2026-01-01T05:30", Some("Asia/Tehran"), now).unwrap();
        let baseline = id::<VersionId>(10);
        let change_id = id::<ChangeId>(20 + pub_n);
        let creator = id::<AdminId>(1);
        let draft = ChangeDraft::new(
            change_id,
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            baseline,
            creator,
        )
        .append_revision(
            ChangeRevision::new(
                id::<RevisionId>(30 + pub_n),
                change_id,
                1,
                ChangeValue::Number(12),
                Some(schedule.clone()),
                creator,
                now,
            ),
            None,
        )
        .unwrap();
        let report = PreviewReport::new(
            id::<PreviewId>(40 + pub_n),
            &draft,
            id::<AdminId>(2),
            ImpactProvenance::new("policy/v1", "ledger", now).unwrap(),
            EffectRule::new("new-only").unwrap(),
            vec![PopulationEvidence::known("items", 0)],
        )
        .unwrap();
        let approval =
            Approval::new(id::<ApprovalId>(50 + pub_n), id::<AdminId>(3), &report, now).unwrap();
        let scheduler = AdminState::new(
            id::<AdminId>(4 + pub_n),
            Eligibility::Active,
            SecurityEpoch::new(5),
        );
        PublicationRequest::new_scheduled(
            id::<PublicationId>(pub_n),
            &scheduler,
            &draft,
            &approval,
            &report,
            baseline,
            &schedule,
            prev,
        )
        .unwrap()
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn publication_repository_port_is_mockable() {
        let mut mock = MockPublicationRepository::new();
        let mut tx = TxHandle::new(StoreId::new(), TransactionMode::ReadWrite, ());
        let req = sample_request(1, None);
        let pub_id = req.id();
        let change_id = req.change_id();

        assert!(DuePublicationsQuery::new(datetime!(2026-01-01 02:00 UTC), 0).is_err());
        let due_query = DuePublicationsQuery::new(datetime!(2026-01-01 02:00 UTC), 25).unwrap();
        assert_eq!(due_query.limit(), 25);

        // 1. Idempotent request_or_retry creation & payload conflict
        let req_clone = req.clone();
        mock.expect_request_or_retry()
            .times(1)
            .return_once(move |_, _| Ok(req_clone));
        let created = mock.request_or_retry(&mut tx, req.clone()).await.unwrap();
        assert_eq!(created.id(), pub_id);
        assert_eq!(created.scheduling_admin_id(), req.scheduling_admin_id());
        assert_eq!(
            created.scheduling_security_epoch(),
            req.scheduling_security_epoch()
        );
        assert_eq!(created.approver_id(), req.approver_id());

        mock.expect_request_or_retry()
            .times(1)
            .return_once(|_, _| Err(DomainError::conflict(ErrorCode::IdempotencyConflict)));
        assert_eq!(
            mock.request_or_retry(&mut tx, req.clone())
                .await
                .unwrap_err()
                .code(),
            ErrorCode::IdempotencyConflict
        );

        // 2. Conditional block on unavailable evidence & retry reopening
        let expected_pending = ExpectedPublicationState::from_request(&req);
        let mut blocked_req = req.clone();
        blocked_req
            .mark_blocked(PublicationBlockedReason::EvidenceUnavailable)
            .unwrap();
        let blocked_clone = blocked_req.clone();
        mock.expect_block()
            .times(1)
            .return_once(move |_, _, _| Ok(blocked_clone));
        let after_block = mock
            .block(
                &mut tx,
                expected_pending,
                PublicationBlockedReason::EvidenceUnavailable,
            )
            .await
            .unwrap();
        assert_eq!(after_block.state(), PublicationState::Blocked);
        assert_eq!(
            after_block.blocked_reason(),
            Some(PublicationBlockedReason::EvidenceUnavailable)
        );

        // Bounded due candidate read includes pending and retryable blocked rows
        let blocked_due = after_block.clone();
        mock.expect_due_candidates()
            .times(1)
            .return_once(move |_, _| Ok(vec![blocked_due]));
        let due = mock.due_candidates(&mut tx, due_query).await.unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].state(), PublicationState::Blocked);

        // Lock for update in short final UoW
        let locked_clone = after_block.clone();
        mock.expect_lock()
            .times(1)
            .return_once(move |_, _| Ok(Some(locked_clone)));
        let locked = mock.lock(&mut tx, pub_id).await.unwrap().unwrap();
        assert_eq!(locked.id(), pub_id);

        // Conditional complete
        let expected_blocked = ExpectedPublicationState::from_request(&locked);
        let mut completed_req = locked.clone();
        let v_new = id::<VersionId>(99);
        completed_req
            .mark_completed(v_new, datetime!(2026-01-01 02:05 UTC))
            .unwrap();
        let completed_clone = completed_req.clone();
        mock.expect_complete()
            .times(1)
            .return_once(move |_, _, _, _| Ok(completed_clone));
        let done = mock
            .complete(
                &mut tx,
                expected_blocked,
                v_new,
                datetime!(2026-01-01 02:05 UTC),
            )
            .await
            .unwrap();
        assert_eq!(done.state(), PublicationState::Completed);
        assert_eq!(done.completed_version_id(), Some(v_new));

        // Conditional cancel & reschedule linkage
        let mut cancelled_req = req.clone();
        cancelled_req
            .mark_cancelled(
                PublicationCancellationReason::SchedulingAdminRevoked,
                datetime!(2026-01-01 02:00 UTC),
            )
            .unwrap();
        let cancelled_clone = cancelled_req.clone();
        mock.expect_cancel()
            .times(1)
            .return_once(move |_, _, _, _| Ok(cancelled_clone));
        let cancelled = mock
            .cancel(
                &mut tx,
                ExpectedPublicationState::from_request(&req),
                PublicationCancellationReason::SchedulingAdminRevoked,
                datetime!(2026-01-01 02:00 UTC),
            )
            .await
            .unwrap();
        assert_eq!(cancelled.state(), PublicationState::Cancelled);
        assert_eq!(
            cancelled.cancellation_reason(),
            Some(PublicationCancellationReason::SchedulingAdminRevoked)
        );

        let rescheduled = sample_request(2, Some(&cancelled));
        assert_eq!(rescheduled.reschedules_publication_id(), Some(pub_id));

        // Exact-ID get & change history list for outcome resolution
        let done_clone = done.clone();
        mock.expect_get()
            .times(1)
            .return_once(move |_, _| Ok(Some(done_clone)));
        assert_eq!(
            mock.get(&mut tx, pub_id).await.unwrap().unwrap().state(),
            PublicationState::Completed
        );

        mock.expect_for_change()
            .times(1)
            .return_once(move |_, _| Ok(vec![done]));
        assert_eq!(mock.for_change(&mut tx, change_id).await.unwrap().len(), 1);
    }
}
