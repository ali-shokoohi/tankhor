//! Restricted, current-history grant. Only the private composition installs an
//! evidence verifier. A transport payload is never an authorization by itself.
use crate::{
    domain::{
        admin_state::Eligibility,
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
    },
    ports::{
        admin_repository::{AdminRepository, RestoreClaim},
        audit_repository::AuditRepository,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::AdminId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

type Verifier<'a> = dyn Fn(&[u8]) -> Result<RestoreClaim, DomainError> + Sync + 'a;
pub struct RestoreAuthorizeEnrollment<'a> {
    uow: &'a dyn UnitOfWork,
    admins: &'a dyn AdminRepository,
    audit: &'a dyn AuditRepository,
    authority: Option<(&'a Verifier<'a>, &'a dyn Clock, &'a dyn IdGenerator)>,
}
fn refused() -> DomainError {
    DomainError::forbidden(ErrorCode::PermissionDenied)
}
impl<'a> RestoreAuthorizeEnrollment<'a> {
    #[must_use]
    pub const fn new(
        uow: &'a dyn UnitOfWork,
        admins: &'a dyn AdminRepository,
        audit: &'a dyn AuditRepository,
    ) -> Self {
        Self {
            uow,
            admins,
            audit,
            authority: None,
        }
    }
    /// Composition-time policy; never selected by an input field.
    #[must_use]
    pub fn with_authority(
        mut self,
        verify: &'a Verifier<'a>,
        clock: &'a dyn Clock,
        ids: &'a dyn IdGenerator,
    ) -> Self {
        self.authority = Some((verify, clock, ids));
        self
    }
    /// Returns true only for a newly committed grant. An unknown commit may
    /// be recognized by read-only inspection, never by issuing the grant again.
    /// # Errors
    /// Rejects missing or invalid evidence, changed identity, expired authority,
    /// conflicting disposition and unreconciled commit outcomes.
    pub async fn execute(
        &self,
        target: AdminId,
        evidence: Option<&[u8]>,
    ) -> Result<bool, DomainError> {
        let raw = evidence.ok_or_else(refused)?;
        let (verify, clock, ids) = self.authority.ok_or_else(refused)?;
        let claim = verify(raw)?;
        if claim.target != target {
            return Err(refused());
        }
        let event = ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let work=async{
            let targets=self.admins.lock(&mut tx,vec![target]).await?;
            let now=clock.now().await?;
            if !matches!(targets.as_slice(),[admin] if admin.id()==target && admin.eligibility()==Eligibility::Deactivated) || now<claim.issued_at || now>=claim.expires_at{return Err(refused())}
            let fresh=self.admins.reserve_restore(&mut tx,&claim,event).await?;
            if fresh {self.audit.append(&mut tx,AuditEntry::try_from(AuditInput{id:event,event_key:event,actor:Some(Actor::RecoveryCoordinator(claim.coordinator)),action:Some(AuditAction::RestoreEnrollmentGranted),subject:Some(Subject::Admin(target)),occurred_at:Some(now),reason:Some(ReasonCode::AdminRecovery),metadata:AuditMetadata::None})?).await?;}
            Ok(fresh)
        }.await;
        let fresh = match work {
            Ok(fresh) => fresh,
            Err(e) => {
                self.uow.rollback(tx).await?;
                return Err(e);
            }
        };
        match self.uow.commit(tx).await {
            Ok(()) => Ok(fresh),
            Err(e) if e.code() == ErrorCode::CommitOutcomeUnknown => {
                let mut read = self.uow.begin(TransactionMode::ReadOnly).await?;
                let observed = self.admins.matches_restore(&mut read, &claim).await;
                self.uow.rollback(read).await?;
                if observed? { Ok(false) } else { Err(e) }
            }
            Err(e) => Err(e),
        }
    }
}
