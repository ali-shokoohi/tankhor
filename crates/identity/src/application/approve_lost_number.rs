//! Reviewed support approval: one currently authorised, second-factor Console admin
//! explicitly approves a specific reviewed replacement case. The actor is DERIVED from the
//! verified session (never posted); the action stores a server-held single-use approval and
//! can neither rebind the number nor sign anyone in (no session, origin or id ports).

use admin::{
    domain::auth_state::BindingDigest as ConsoleDigest, ports::admin_repository::AdminRepository,
    ports::session_store::SessionStore,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId},
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::Duration;

use crate::{
    domain::phone::normalize_phone,
    ports::{
        AccountRepository, AccountState, ChallengeState, ChangeProofId, IdentityCrypto,
        OperationKey, OtpBinding, OtpRepository, ReviewReason, ReviewedApproval,
        ReviewedApprovalId,
    },
};

pub struct ApproveLostNumber<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub sessions: &'a dyn SessionStore,
    pub admins: &'a dyn AdminRepository,
    pub accounts: &'a dyn AccountRepository,
    pub otps: &'a dyn OtpRepository,
    pub crypto: &'a dyn IdentityCrypto,
    pub clock: &'a dyn Clock,
    pub approval_lifetime: Duration,
}

#[derive(Debug)]
pub struct ApprovalInput<'a> {
    /// Digest of the presenting Console session; reauthorised at this mutation.
    pub actor: ConsoleDigest,
    pub case: OperationKey,
    pub reason: Option<ReviewReason>,
    pub account: AccountId,
    pub expected_phone_version: u64,
    pub replacement: &'a str,
    pub proof: ChangeProofId,
    pub proof_challenge: UserChallengeId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOutcome {
    Approved { approval: ReviewedApprovalId },
    Refused,
}

impl ApproveLostNumber<'_> {
    /// Persist exactly one single-use approval bound to the reviewed case, reason, account,
    /// current phone version, canonical replacement digest and this specific fresh proof.
    ///
    /// # Errors
    /// Propagates dependency failures after rollback. Authority, eligibility, ownership and
    /// proof-binding failures return `Refused` with nothing written.
    pub async fn execute(&self, input: ApprovalInput<'_>) -> Result<ApprovalOutcome, DomainError> {
        // Without an explicit reviewed reason there is no mutation to authorize at all.
        let Some(reason) = input.reason else {
            return Ok(ApprovalOutcome::Refused);
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        match self.approve(&mut tx, &input, reason).await {
            Ok(outcome @ ApprovalOutcome::Approved { .. }) => {
                self.uow.commit(tx).await?;
                Ok(outcome)
            }
            Ok(refusal) => {
                self.uow.rollback(tx).await?;
                Ok(refusal)
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }

    async fn approve(
        &self,
        tx: &mut TxHandle,
        input: &ApprovalInput<'_>,
        reason: ReviewReason,
    ) -> Result<ApprovalOutcome, DomainError> {
        let now = self.clock.now().await?;
        // Reauthorize the Console session at the mutation itself; any authority failure
        // (incomplete second factor, expiry, idle timeout, revoked session, epoch change)
        // refuses: prior read-only access is never sufficient.
        let Ok(session) = self
            .sessions
            .check_current(tx, input.actor.clone(), now)
            .await
        else {
            return Ok(ApprovalOutcome::Refused);
        };
        let locked = self.admins.lock(tx, vec![session.admin_id()]).await?;
        let Some(admin) = locked.first() else {
            return Ok(ApprovalOutcome::Refused);
        };
        if session.check_access(admin, now).is_err() {
            return Ok(ApprovalOutcome::Refused);
        }
        let actor = session.admin_id();
        // Ownership fence: the subject account must be live at the reviewed phone version.
        let Some(account) = self.accounts.lock_account(tx, input.account).await? else {
            return Ok(ApprovalOutcome::Refused);
        };
        if account.state != AccountState::Active
            || account.phone_version != input.expected_phone_version
        {
            return Ok(ApprovalOutcome::Refused);
        }
        // The proof must be this case's fresh, unused replacement-number proof.
        let Some(proof) = self.otps.lock_change_proof(tx, input.proof).await? else {
            return Ok(ApprovalOutcome::Refused);
        };
        if proof.consumed_at.is_some() || now >= proof.expires_at {
            return Ok(ApprovalOutcome::Refused);
        }
        let OtpBinding::ReviewedReplacement { case, scope } = proof.binding else {
            return Ok(ApprovalOutcome::Refused);
        };
        if case != input.case
            || scope.account != account.id
            || scope.phone_version != account.phone_version
        {
            return Ok(ApprovalOutcome::Refused);
        }
        // The proof must come from exactly the challenge that verified this number.
        let Some(challenge) = self.otps.lock_challenge(tx, input.proof_challenge).await? else {
            return Ok(ApprovalOutcome::Refused);
        };
        if challenge.state != ChallengeState::Consumed
            || challenge.binding != proof.binding
            || ChangeProofId::new(*challenge.digest.as_bytes()) != input.proof
            || challenge.phone != scope.phone
        {
            return Ok(ApprovalOutcome::Refused);
        }
        // The replacement typed now must be the canonical number the proof established.
        let number = normalize_phone(input.replacement)?;
        let digest = self.crypto.lookup_digest(&number).await?;
        if digest != scope.phone {
            return Ok(ApprovalOutcome::Refused);
        }
        let expires_at = now
            .checked_add(self.approval_lifetime)
            .filter(|until| *until > now)
            .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?;
        // The persistence contract forbids an approval outliving the specific proof it
        // attests; cap the window so the reviewed decision stays spendable-or-expired
        // exactly with its proof.
        let expires_at = expires_at.min(proof.expires_at);
        // One approval per specific fresh proof, ever: identity derives from the proof.
        let approval = ReviewedApproval {
            id: ReviewedApprovalId::new(*input.proof.as_bytes()),
            case: input.case,
            reason,
            actor,
            proof: input.proof,
            scope,
            expires_at,
            consumed_at: None,
        };
        self.accounts.put_approval(tx, &approval).await?;
        Ok(ApprovalOutcome::Approved {
            approval: approval.id,
        })
    }
}
