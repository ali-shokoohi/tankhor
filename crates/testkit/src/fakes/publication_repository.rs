use super::store::FakeStore;
use admin::{
    domain::publication::{
        PublicationBlockedReason, PublicationCancellationReason, PublicationRequest,
        PublicationState,
    },
    ports::publication_repository::{
        DuePublicationsQuery, ExpectedPublicationState, PublicationRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{ChangeId, PublicationId, VersionId},
    ports::unit_of_work::TxHandle,
};
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct FakePublicationRepository {
    store: FakeStore,
}

impl FakePublicationRepository {
    #[must_use]
    pub const fn new(store: FakeStore) -> Self {
        Self { store }
    }
}

fn payload_matches(existing: &PublicationRequest, request: &PublicationRequest) -> bool {
    existing.change_id() == request.change_id()
        && existing.subject() == request.subject()
        && existing.revision_id() == request.revision_id()
        && existing.preview_id() == request.preview_id()
        && existing.approval_id() == request.approval_id()
        && existing.baseline_version_id() == request.baseline_version_id()
        && existing.scheduled_at() == request.scheduled_at()
        && existing.zone() == request.zone()
        && existing.scheduling_admin_id() == request.scheduling_admin_id()
        && existing.scheduling_security_epoch() == request.scheduling_security_epoch()
        && existing.approver_id() == request.approver_id()
        && existing.reschedules_publication_id() == request.reschedules_publication_id()
        && existing.is_urgent() == request.is_urgent()
}

#[async_trait::async_trait]
impl PublicationRepository for FakePublicationRepository {
    async fn request_or_retry(
        &self,
        tx: &mut TxHandle,
        request: PublicationRequest,
    ) -> Result<PublicationRequest, DomainError> {
        self.store.with_write(tx, |state| {
            if let Some(existing) = state.publications.get(&request.id()) {
                if !payload_matches(existing, &request) {
                    return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
                }
                // Terminal states return the stored result idempotently.
                match existing.state() {
                    PublicationState::Completed | PublicationState::Cancelled => {
                        return Ok(existing.clone());
                    }
                    PublicationState::Pending | PublicationState::Blocked => {}
                }
                let mut next = existing.clone();
                next.reopen_for_retry()?;
                state.publications.insert(next.id(), next.clone());
                return Ok(next);
            }
            if state
                .publications
                .values()
                .any(|p| p.approval_id() == request.approval_id())
            {
                return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
            }
            state.publications.insert(request.id(), request.clone());
            Ok(request)
        })
    }

    async fn get(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError> {
        self.store
            .with_read(tx, |state| Ok(state.publications.get(&id).cloned()))
    }

    async fn for_change(
        &self,
        tx: &mut TxHandle,
        change_id: ChangeId,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        self.store.with_read(tx, |state| {
            let mut result: Vec<_> = state
                .publications
                .values()
                .filter(|p| p.change_id() == change_id)
                .cloned()
                .collect();
            result.sort_by_key(|p| (p.scheduled_at(), p.id()));
            Ok(result)
        })
    }

    async fn due_candidates(
        &self,
        tx: &mut TxHandle,
        query: DuePublicationsQuery,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        self.store.with_read(tx, |state| {
            let mut due: Vec<_> = state
                .publications
                .values()
                .filter(|p| {
                    matches!(
                        p.state(),
                        PublicationState::Pending | PublicationState::Blocked
                    ) && p.scheduled_at() <= query.now()
                })
                .cloned()
                .collect();
            due.sort_by_key(|p| (p.scheduled_at(), p.id()));
            due.truncate(usize::from(query.limit()));
            Ok(due)
        })
    }

    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: PublicationId,
    ) -> Result<Option<PublicationRequest>, DomainError> {
        self.store
            .with_read(tx, |state| Ok(state.publications.get(&id).cloned()))
    }

    async fn complete(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        completed_version_id: VersionId,
        completed_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError> {
        self.store.with_write(tx, |state| {
            let current = state
                .publications
                .get(&expected.publication_id)
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            if current.state() == PublicationState::Completed {
                if current.completed_version_id() == Some(completed_version_id)
                    && current.completed_at() == Some(completed_at)
                {
                    return Ok(current.clone());
                }
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            if ExpectedPublicationState::from_request(current) != expected {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            let mut next = current.clone();
            next.mark_completed(completed_version_id, completed_at)?;
            state.publications.insert(next.id(), next.clone());
            Ok(next)
        })
    }

    async fn block(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationBlockedReason,
    ) -> Result<PublicationRequest, DomainError> {
        self.store.with_write(tx, |state| {
            let current = state
                .publications
                .get(&expected.publication_id)
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            if ExpectedPublicationState::from_request(current) != expected {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            let mut next = current.clone();
            next.mark_blocked(reason)?;
            state.publications.insert(next.id(), next.clone());
            Ok(next)
        })
    }

    async fn cancel(
        &self,
        tx: &mut TxHandle,
        expected: ExpectedPublicationState,
        reason: PublicationCancellationReason,
        cancelled_at: OffsetDateTime,
    ) -> Result<PublicationRequest, DomainError> {
        self.store.with_write(tx, |state| {
            let current = state
                .publications
                .get(&expected.publication_id)
                .ok_or_else(|| DomainError::conflict(ErrorCode::StaleRevision))?;
            if current.state() == PublicationState::Cancelled {
                if current.cancellation_reason() == Some(reason)
                    && current.cancelled_at() == Some(cancelled_at)
                {
                    return Ok(current.clone());
                }
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            if ExpectedPublicationState::from_request(current) != expected {
                return Err(DomainError::conflict(ErrorCode::StaleRevision));
            }
            let mut next = current.clone();
            next.mark_cancelled(reason, cancelled_at)?;
            state.publications.insert(next.id(), next.clone());
            Ok(next)
        })
    }
}
