//! FR-002: discover factor choices only through a live browser-bound primary proof.
use crate::{
    domain::{
        auth_state::{AuthPurpose, BindingDigest},
        credential_state::CredentialKind,
    },
    ports::{
        admin_credential_repository::AdminCredentialRepository,
        session_store::{PendingCheck, SessionStore},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::CredentialId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

pub struct FactorChoice {
    pub id: CredentialId,
    pub kind: CredentialKind,
    pub revision: u64,
}

pub struct FactorChoices {
    pub proof: PendingCheck,
    pub choices: Vec<FactorChoice>,
}

pub struct GetFactorChoices<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub credentials: &'a dyn AdminCredentialRepository,
    pub clock: &'a dyn Clock,
}

impl GetFactorChoices<'_> {
    /// # Errors
    /// Refuses invalid proof, mismatched browser, expired or superseded authority.
    pub async fn execute(
        &self,
        reference: BindingDigest,
        browser: BindingDigest,
    ) -> Result<FactorChoices, DomainError> {
        let now = self.clock.now().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let result = async {
            let binding = self
                .sessions
                .primary_binding(
                    &mut tx,
                    reference.clone(),
                    browser,
                    AuthPurpose::SignIn,
                    now,
                )
                .await?;
            let records = self
                .credentials
                .list_active(&mut tx, binding.target)
                .await?;
            let mut choices = Vec::with_capacity(records.len());
            for record in records {
                let state = record.state();
                if state.admin_id() != binding.target {
                    return Err(DomainError::unauthorised(ErrorCode::AuthenticationRequired));
                }
                state.check_current(binding.epoch, state.revision())?;
                choices.push(FactorChoice {
                    id: state.id(),
                    kind: state.kind(),
                    revision: state.revision(),
                });
            }
            Ok(FactorChoices {
                proof: PendingCheck {
                    reference,
                    binding,
                    now,
                },
                choices,
            })
        }
        .await;
        match result {
            Ok(view) => {
                self.uow.commit(tx).await?;
                Ok(view)
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }
}
