//! Locale/theme settings for the authorised end-user account, with no profile coupling.

use kernel::{error::DomainError, ports::unit_of_work::TransactionMode};

use crate::{
    application::access::{AccountView, CurrentAccount},
    ports::{Bearer, Preferences},
};

pub struct IdentitySettings<'a> {
    pub access: CurrentAccount<'a>,
}

impl IdentitySettings<'_> {
    /// Current preferences for the bearer's account, or `None` when not signed in.
    ///
    /// # Errors
    /// Propagates dependency failures without granting access.
    pub async fn read(&self, bearer: Option<&Bearer>) -> Result<Option<AccountView>, DomainError> {
        self.access.execute(bearer).await
    }

    /// Write preferences under the caller's expected account version.
    ///
    /// # Errors
    /// Propagates a repository conflict (stale version) after rollback; a refused,
    /// unauthorised or rolled-back update changes nothing.
    pub async fn update(
        &self,
        bearer: &Bearer,
        expected_version: u64,
        preferences: Preferences,
    ) -> Result<Option<AccountView>, DomainError> {
        let mut tx = self.access.uow.begin(TransactionMode::ReadWrite).await?;
        match self.access.authorize_mutation(&mut tx, bearer).await? {
            None => {
                self.access.uow.rollback(tx).await?;
                Ok(None)
            }
            Some(view) => {
                match self
                    .access
                    .accounts
                    .update_preferences(&mut tx, view.account, expected_version, preferences)
                    .await
                {
                    Ok(()) => {
                        self.access.uow.commit(tx).await?;
                        Ok(Some(AccountView {
                            account: view.account,
                            preferences,
                        }))
                    }
                    Err(error) => {
                        self.access.uow.rollback(tx).await?;
                        Err(error)
                    }
                }
            }
        }
    }
}
