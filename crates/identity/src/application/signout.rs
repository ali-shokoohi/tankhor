//! Revoke only the current end-user session after checking its live authority.

use kernel::{error::DomainError, ports::unit_of_work::TransactionMode};

use crate::ports::Bearer;

use super::access::CurrentAccount;

pub struct SignOut<'a> {
    pub access: CurrentAccount<'a>,
}

impl SignOut<'_> {
    /// Return true only when this request has committed a targeted revocation.
    /// Unknown, stale and already revoked sessions make no change.
    ///
    /// # Errors
    /// Propagates dependency failures, including an unknown commit outcome.
    pub async fn execute(&self, bearer: &Bearer) -> Result<bool, DomainError> {
        let mut tx = self.access.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let Some((_, session, now)) = self.access.resolve(&mut tx, bearer).await? else {
                return Ok(false);
            };
            self.access
                .sessions
                .revoke_session(&mut tx, session.id, now)
                .await?;
            Ok(true)
        }
        .await;
        if matches!(result, Ok(true)) {
            self.access.uow.commit(tx).await?;
        } else {
            self.access.uow.rollback(tx).await?;
        }
        result
    }
}
