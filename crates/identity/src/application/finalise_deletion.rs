//! Erase due identities without asserting completion by other owners.

use std::num::NonZeroU32;

use kernel::{
    error::DomainError,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

use crate::ports::{
    AccountRepository, DueDeletion, IdentityAuditEvent, IdentityAuditRepository, OperationKey,
};

pub struct FinaliseDeletion<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub clock: &'a dyn Clock,
    pub accounts: &'a dyn AccountRepository,
    pub audit: &'a dyn IdentityAuditRepository,
}

impl FinaliseDeletion<'_> {
    /// Read a bounded page of candidates. The scan does not authorise erasure.
    ///
    /// # Errors
    /// Propagates clock and transaction failures.
    pub async fn scan(
        &self,
        after: Option<DueDeletion>,
        limit: NonZeroU32,
    ) -> Result<Vec<DueDeletion>, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let now = self.clock.now().await?;
        self.accounts.scan_due(&mut tx, after, now, limit).await
    }

    /// Erase a still-pending identity and record its anonymous disposition atomically.
    ///
    /// # Errors
    /// Propagates read, write and commit failures without claiming completion.
    pub async fn finalise(&self, candidate: DueDeletion) -> Result<bool, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let Some(terms) = self
            .accounts
            .lock_pending_deletion(&mut tx, candidate.request)
            .await?
        else {
            return Ok(false);
        };
        let now = self.clock.now().await?;
        if terms.deadline != candidate.deadline || now < terms.deadline {
            return Ok(false);
        }
        if !self.accounts.scrub_identity(&mut tx, terms.id, now).await? {
            return Ok(false);
        }
        let mut key = *b"identity-erase-1________________";
        key[16..].copy_from_slice(terms.id.as_uuid().as_bytes());
        self.audit
            .append(
                &mut tx,
                OperationKey::new(key),
                &IdentityAuditEvent::IdentityErased {
                    request: terms.id,
                    occurred_at: now,
                },
            )
            .await?;
        self.uow.commit(tx).await?;
        Ok(true)
    }
}
