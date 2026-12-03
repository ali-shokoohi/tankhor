//! Restore through the transaction that verifies the fresh pending-lifecycle proof.

use kernel::{
    error::{DomainError, ErrorCode},
    ids::DeletionRequestId,
    ports::unit_of_work::TxHandle,
};
use time::OffsetDateTime;

use crate::{
    domain::deletion::DeletionDisposition,
    ports::{AccountRecord, AccountRepository, AccountState, FrozenDeletion, PhoneDigest},
};

pub(super) struct LockedRestore {
    account: AccountRecord,
    request: FrozenDeletion,
}

impl LockedRestore {
    /// Only a proof scoped to the current pending request for this phone is eligible.
    pub(super) async fn lock(
        accounts: &dyn AccountRepository,
        tx: &mut TxHandle,
        phone: PhoneDigest,
        request: DeletionRequestId,
    ) -> Result<Option<Self>, DomainError> {
        let Some(account) = accounts.lock_phone(tx, phone).await?.filter(|account| {
            account.phone.digest == phone && account.state == AccountState::PendingDeletion(request)
        }) else {
            return Ok(None);
        };
        Ok(accounts
            .lock_pending_deletion(tx, request)
            .await?
            .filter(|frozen| frozen.id == request && frozen.account == account.id)
            .map(|request| Self { account, request }))
    }

    pub(super) fn recoverable(&self, now: OffsetDateTime) -> Result<bool, DomainError> {
        Ok(
            DeletionDisposition::pending(&self.account, &self.request, Ok(now))?
                == Some(DeletionDisposition::Recoverable),
        )
    }

    /// The caller consumes the matching proof before this write and commits the new session with it.
    pub(super) async fn apply(
        self,
        accounts: &dyn AccountRepository,
        tx: &mut TxHandle,
        now: OffsetDateTime,
    ) -> Result<AccountRecord, DomainError> {
        let restored = accounts.restore_account(tx, self.request.id, now).await?;
        if restored.id != self.account.id
            || restored.state != AccountState::Active
            || restored.generation != self.account.generation
            || restored.phone_version != self.account.phone_version
            || restored.phone.digest != self.account.phone.digest
        {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        Ok(restored)
    }
}
