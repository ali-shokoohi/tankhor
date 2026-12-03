//! Read current end-user authority from the session and account, not from request input.

use kernel::{
    error::DomainError,
    ids::AccountId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};

use crate::ports::{
    AccountRepository, AccountState, Bearer, IdentityCrypto, Preferences, SessionRecord,
    SessionRepository,
};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountView {
    pub account: AccountId,
    pub preferences: Preferences,
}

pub struct CurrentAccount<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub accounts: &'a dyn AccountRepository,
    pub sessions: &'a dyn SessionRepository,
    pub clock: &'a dyn Clock,
    pub crypto: &'a dyn IdentityCrypto,
}

impl CurrentAccount<'_> {
    /// Return the account visible under the current end-user cookie.
    ///
    /// # Errors
    /// Propagates dependency failures without granting access.
    pub async fn execute(
        &self,
        bearer: Option<&Bearer>,
    ) -> Result<Option<AccountView>, DomainError> {
        let Some(bearer) = bearer else {
            return Ok(None);
        };
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        self.in_transaction(&mut tx, bearer).await
    }

    pub(super) async fn in_transaction(
        &self,
        tx: &mut TxHandle,
        bearer: &Bearer,
    ) -> Result<Option<AccountView>, DomainError> {
        Ok(self.resolve(tx, bearer).await?.map(|(view, _, _)| view))
    }

    /// Recheck authority, including revocation, inside the transaction doing the write.
    ///
    /// # Errors
    /// Refuses a non-writable transaction and propagates repository and clock failures.
    pub async fn authorize_mutation(
        &self,
        tx: &mut TxHandle,
        bearer: &Bearer,
    ) -> Result<Option<AccountView>, DomainError> {
        tx.require_writable()?;
        self.in_transaction(tx, bearer).await
    }

    pub(super) async fn resolve(
        &self,
        tx: &mut TxHandle,
        bearer: &Bearer,
    ) -> Result<Option<(AccountView, SessionRecord, OffsetDateTime)>, DomainError> {
        let digest = self.crypto.digest_bearer(bearer).await?;
        let Some(session) = self.sessions.find_session(tx, digest).await? else {
            return Ok(None);
        };
        let Some(account) = self.accounts.lock_account(tx, session.account).await? else {
            return Ok(None);
        };
        let now = self.clock.now().await?;
        Ok((session.revoked_at.is_none()
            && session.issued_at <= now
            && now < session.expires_at
            && account.state == AccountState::Active
            && account.generation == session.generation)
            .then_some((
                AccountView {
                    account: account.id,
                    preferences: account.preferences,
                },
                session,
                now,
            )))
    }
}
