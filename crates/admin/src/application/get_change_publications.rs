//! Read-only listing of the publication requests persisted for one change.
//!
//! Returns the exact persisted state (including the typed blocked reason) without any writes.
use crate::{
    domain::{auth_state::BindingDigest, publication::PublicationRequest},
    ports::{
        admin_repository::AdminRepository, publication_repository::PublicationRepository,
        session_store::SessionStore,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::ChangeId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct GetChangePublicationsInput {
    pub actor: BindingDigest,
    pub change: String,
}

pub struct GetChangePublications<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub publications: &'a dyn PublicationRepository,
    pub clock: &'a dyn Clock,
}

impl GetChangePublications<'_> {
    /// Returns every persisted publication request for the change, in repository order.
    ///
    /// # Errors
    /// Returns validation or authorisation errors.
    pub async fn execute(
        &self,
        input: GetChangePublicationsInput,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        let change_id: ChangeId = input
            .change
            .parse()
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        let now = self.clock.now().await?;

        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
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
            self.publications.for_change(&mut tx, change_id).await
        }
        .await;
        match result {
            Ok(output) => {
                self.uow.commit(tx).await?;
                Ok(output)
            }
            Err(error) => {
                let _ = self.uow.rollback(tx).await;
                Err(error)
            }
        }
    }
}

fn denied() -> DomainError {
    DomainError::forbidden(ErrorCode::PermissionDenied)
}
