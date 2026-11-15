//! Read-only publication state query.
//!
//! Returns the exact persisted state without any writes or mutations.
use crate::{
    domain::{auth_state::BindingDigest, publication::PublicationRequest},
    ports::{
        admin_repository::AdminRepository, publication_repository::PublicationRepository,
        session_store::SessionStore,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::PublicationId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct GetPublicationInput {
    pub actor: BindingDigest,
    pub publication: String,
}

pub struct GetPublication<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub publications: &'a dyn PublicationRepository,
    pub clock: &'a dyn Clock,
}

impl GetPublication<'_> {
    /// Returns the exact persisted publication state.
    ///
    /// # Errors
    /// Returns validation, authorisation, or not-found errors.
    pub async fn execute(
        &self,
        input: GetPublicationInput,
    ) -> Result<PublicationRequest, DomainError> {
        let publication_id = parse::<PublicationId>(&input.publication)?;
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

            let publication = self
                .publications
                .get(&mut tx, publication_id)
                .await?
                .ok_or_else(|| DomainError::validation(ErrorCode::NotFound))?;

            Ok(publication)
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
