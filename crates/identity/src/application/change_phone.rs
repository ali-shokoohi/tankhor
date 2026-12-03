//! Ordinary same-person phone change: two fresh bound proofs rebind the number on the
//! SAME active account. This service can never sign anyone in, create an account or take
//! an origin — it holds no id-generator or origin ports at all, and its only session
//! access is the read-only authorization check of the presenting bearer.

use kernel::{
    error::DomainError,
    ids::{AccountId, UserChallengeId},
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::OffsetDateTime;

use crate::{
    domain::phone,
    ports::{
        AccountRepository, AccountState, Bearer, ChallengeRecord, ChallengeState, ChangeProof,
        ChangeProofId, ChangeScope, IdentityAuditEvent, IdentityAuditRepository, IdentityCrypto,
        OperationKey, OtpBinding, OtpRepository, PhoneDigest, PhoneRecord, ReviewedApprovalId,
        SessionRepository,
    },
};

pub struct ChangePhone<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub accounts: &'a dyn AccountRepository,
    pub sessions: &'a dyn SessionRepository,
    pub otps: &'a dyn OtpRepository,
    pub clock: &'a dyn Clock,
    pub crypto: &'a dyn IdentityCrypto,
}

#[derive(Debug)]
pub struct ChangeInput<'a> {
    pub bearer: &'a Bearer,
    pub expected_phone_version: u64,
    pub old_proof: ChangeProofId,
    /// The exact challenge whose verified digits bound the old-number proof.
    pub old_challenge: UserChallengeId,
    pub new_proof: ChangeProofId,
    /// The exact challenge whose verified digits bound the new-number proof.
    pub new_challenge: UserChallengeId,
    /// Canonical replacement number as typed; only its keyed digest and the account-bound
    /// envelope ever reach storage.
    pub replacement: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeOutcome {
    Changed { account: AccountId },
    InvalidProof,
    Conflict,
}

impl ChangePhone<'_> {
    /// Consume both fresh change proofs and rebind the number inside one transaction.
    ///
    /// # Errors
    /// Propagates dependency failures after rollback. Refusals return their outcome with
    /// the transaction rolled back: purpose, binding, expiry, reuse, a superseded old
    /// number, a proof that verified a different number, or a live conflicting claim
    /// change nothing.
    pub async fn execute(&self, input: ChangeInput<'_>) -> Result<ChangeOutcome, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        match self.change(&mut tx, &input).await {
            Ok(outcome @ ChangeOutcome::Changed { .. }) => {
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

    async fn change(
        &self,
        tx: &mut TxHandle,
        input: &ChangeInput<'_>,
    ) -> Result<ChangeOutcome, DomainError> {
        // Authorize the presenting bearer against the live session and active account.
        let digest = self.crypto.digest_bearer(input.bearer).await?;
        let Some(session) = self.sessions.find_session(tx, digest).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        let Some(account) = self.accounts.lock_account(tx, session.account).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        let now: OffsetDateTime = self.clock.now().await?;
        if session.revoked_at.is_some()
            || session.issued_at > now
            || now >= session.expires_at
            || account.state != AccountState::Active
            || account.generation != session.generation
        {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // Both proof rows are locked before any validation so a competing spend is
        // serialized ahead of every decision.
        let old_proof = self.otps.lock_change_proof(tx, input.old_proof).await?;
        let new_proof = self.otps.lock_change_proof(tx, input.new_proof).await?;
        let (Some(old_proof), Some(new_proof)) = (old_proof, new_proof) else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if old_proof.consumed_at.is_some()
            || new_proof.consumed_at.is_some()
            || now >= old_proof.expires_at
            || now >= new_proof.expires_at
        {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let (old_scope, new_scope) = binding_scopes(&old_proof, &new_proof);
        let (Some(old_scope), Some(new_scope)) = (old_scope, new_scope) else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if old_scope != new_scope || old_scope.account != account.id {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // Stale expectations conflict before any challenge is consulted.
        if input.expected_phone_version != account.phone_version
            || old_scope.phone_version != account.phone_version
        {
            return Ok(ChangeOutcome::Conflict);
        }
        // Each proof must belong to exactly the challenge that verified it, and that
        // challenge must carry the proof's purpose and bound scope.
        let Some(old_challenge) = self.otps.lock_challenge(tx, input.old_challenge).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        let old_bound = challenge_binds(
            &old_challenge,
            &OtpBinding::OldPhone(old_scope),
            input.old_proof,
        ) && old_challenge.phone == old_scope.phone;
        if !old_bound {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // The proofs must bind the number the account currently has.
        if old_scope.phone != account.phone.digest {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let Some(new_challenge) = self.otps.lock_challenge(tx, input.new_challenge).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if !challenge_binds(
            &new_challenge,
            &OtpBinding::NewPhone(old_scope),
            input.new_proof,
        ) {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // The replacement must be the very number the new challenge proved.
        let replacement = match self
            .replacement_record(tx, input, new_challenge.phone, account.id)
            .await?
        {
            Ok(record) => record,
            Err(refusal) => return Ok(refusal),
        };
        self.otps
            .consume_change_proof(tx, input.old_proof, &old_proof.binding, now)
            .await?;
        self.otps
            .consume_change_proof(tx, input.new_proof, &new_proof.binding, now)
            .await?;
        self.accounts
            .rebind_phone(tx, account.id, input.expected_phone_version, &replacement)
            .await?;
        Ok(ChangeOutcome::Changed {
            account: account.id,
        })
    }

    /// Digest the typed replacement and refuse unless it is exactly the number the new
    /// challenge proved and no live account claims it; encrypt for the subject account.
    async fn replacement_record(
        &self,
        tx: &mut TxHandle,
        input: &ChangeInput<'_>,
        proved: PhoneDigest,
        account_id: AccountId,
    ) -> Result<Result<PhoneRecord, ChangeOutcome>, DomainError> {
        let number = phone::normalize_phone(input.replacement)?;
        let digest = self.crypto.lookup_digest(&number).await?;
        if digest != proved {
            return Ok(Err(ChangeOutcome::InvalidProof));
        }
        if self.accounts.lock_phone(tx, digest).await?.is_some() {
            return Ok(Err(ChangeOutcome::Conflict));
        }
        Ok(Ok(PhoneRecord {
            digest,
            encrypted: self.crypto.protect_phone(account_id, &number).await?,
        }))
    }
}

/// Reviewed support rebind: the stored single-use approval (never a client claim) plus its
/// specific fresh proof move the number on the SAME account, and the attributed audit row
/// commits atomically with both consumptions. This holds no session, origin or id ports,
/// so approval or proof can never sign anyone in, create or merge an account.
pub struct AssistedChange<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub accounts: &'a dyn AccountRepository,
    pub otps: &'a dyn OtpRepository,
    pub crypto: &'a dyn IdentityCrypto,
    pub audit: &'a dyn IdentityAuditRepository,
    pub clock: &'a dyn Clock,
}

#[derive(Debug)]
pub struct AssistedInput<'a> {
    pub approval: ReviewedApprovalId,
    pub proof: ChangeProofId,
    /// The exact challenge whose verified digits bound the replacement-number proof.
    pub proof_challenge: UserChallengeId,
    pub expected_phone_version: u64,
    /// Canonical replacement number as typed; digested and encrypted by this service.
    pub replacement: &'a str,
}

impl AssistedChange<'_> {
    /// Recheck every T070 binding, consume approval and proof, rebind and append the
    /// attributed event inside one transaction.
    ///
    /// # Errors
    /// Propagates dependency failures after rollback, including an audit-append failure:
    /// the rebind and both consumptions then leave the original number and BOTH one-use
    /// records unchanged. Failed rechecks return the refusal outcome with nothing spent.
    pub async fn execute(&self, input: AssistedInput<'_>) -> Result<ChangeOutcome, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        match self.assisted(&mut tx, &input).await {
            Ok(outcome @ ChangeOutcome::Changed { .. }) => {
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

    async fn assisted(
        &self,
        tx: &mut TxHandle,
        input: &AssistedInput<'_>,
    ) -> Result<ChangeOutcome, DomainError> {
        // The stored, server-held approval is the only transfer authority here.
        let Some(approval) = self.accounts.lock_approval(tx, input.approval).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        let now: OffsetDateTime = self.clock.now().await?;
        if approval.consumed_at.is_some() || now >= approval.expires_at {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let Some(account) = self
            .accounts
            .lock_account(tx, approval.scope.account)
            .await?
        else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if account.state != AccountState::Active {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // Recheck the reviewed phone-version fence before consulting any proof.
        if input.expected_phone_version != account.phone_version
            || approval.scope.phone_version != account.phone_version
        {
            return Ok(ChangeOutcome::Conflict);
        }
        // Unreviewed transfers are structurally refused: this proof is the one reviewed.
        if approval.proof != input.proof {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let Some(proof) = self.otps.lock_change_proof(tx, input.proof).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if proof.consumed_at.is_some() || now >= proof.expires_at {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let OtpBinding::ReviewedReplacement { case, scope } = proof.binding else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if case != approval.case || scope != approval.scope {
            return Ok(ChangeOutcome::InvalidProof);
        }
        // The proof must come from exactly the challenge that verified this number.
        let Some(challenge) = self.otps.lock_challenge(tx, input.proof_challenge).await? else {
            return Ok(ChangeOutcome::InvalidProof);
        };
        if !challenge_binds(&challenge, &proof.binding, input.proof)
            || challenge.phone != scope.phone
        {
            return Ok(ChangeOutcome::InvalidProof);
        }
        let record = match self
            .assisted_replacement(tx, input, scope.phone, account.id)
            .await?
        {
            Ok(record) => record,
            Err(refusal) => return Ok(refusal),
        };
        self.accounts
            .consume_approval(tx, input.approval, now)
            .await?;
        self.otps
            .consume_change_proof(tx, input.proof, &proof.binding, now)
            .await?;
        self.accounts
            .rebind_phone(tx, account.id, input.expected_phone_version, &record)
            .await?;
        // Attribution is to the APPROVING actor held in the stored approval.
        self.audit
            .append(
                tx,
                OperationKey::new(*input.approval.as_bytes()),
                &IdentityAuditEvent::AssistedPhoneChange {
                    actor: approval.actor,
                    case: approval.case,
                    reason: approval.reason,
                    occurred_at: now,
                },
            )
            .await?;
        Ok(ChangeOutcome::Changed {
            account: account.id,
        })
    }

    /// Digest the typed replacement and refuse unless it is exactly the number the proof
    /// bound and no live account claims it; encrypt for the subject account.
    async fn assisted_replacement(
        &self,
        tx: &mut TxHandle,
        input: &AssistedInput<'_>,
        proved: PhoneDigest,
        account_id: AccountId,
    ) -> Result<Result<PhoneRecord, ChangeOutcome>, DomainError> {
        let number = phone::normalize_phone(input.replacement)?;
        let digest = self.crypto.lookup_digest(&number).await?;
        if digest != proved {
            return Ok(Err(ChangeOutcome::InvalidProof));
        }
        if self.accounts.lock_phone(tx, digest).await?.is_some() {
            return Ok(Err(ChangeOutcome::Conflict));
        }
        Ok(Ok(PhoneRecord {
            digest,
            encrypted: self.crypto.protect_phone(account_id, &number).await?,
        }))
    }
}

fn binding_scopes(
    old_proof: &ChangeProof,
    new_proof: &ChangeProof,
) -> (Option<ChangeScope>, Option<ChangeScope>) {
    let old = match old_proof.binding {
        OtpBinding::OldPhone(scope) => Some(scope),
        _ => None,
    };
    let new = match new_proof.binding {
        OtpBinding::NewPhone(scope) => Some(scope),
        _ => None,
    };
    (old, new)
}

/// A spent challenge only authorizes its own proof: same row state, purpose and digest bytes.
fn challenge_binds(
    challenge: &ChallengeRecord,
    expected: &OtpBinding,
    proof: ChangeProofId,
) -> bool {
    challenge.state == ChallengeState::Consumed
        && challenge.binding == *expected
        && ChangeProofId::new(*challenge.digest.as_bytes()) == proof
}
