//! Verify a change-purpose one-time code and record exactly one bound change proof.
//!
//! This service deliberately holds **no** account, session, origin or id-generator port:
//! verifying a phone-change code may never resolve or create an account, restore a
//! deletion, issue a sign-in bearer or take an origin. It consumes one matching challenge
//! and persists one fresh, unused [`ChangeProof`] whose identity is the consumed
//! challenge's keyed digest, binding the proof to the subject it was verified for.

use std::net::IpAddr;

use kernel::{
    error::{DomainError, ErrorCode},
    ids::UserChallengeId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::{Duration, OffsetDateTime};

use crate::{
    domain::{otp::ProofReadiness, phone::normalize_phone},
    ports::{
        BindingDigest, ChangeProof, ChangeProofId, IdentityCrypto, OtpBinding, OtpCode,
        OtpRepository, PhoneDigest, RateCharge, RateDecision, RateLimiter, RatePolicy, RatePurpose,
    },
};

/// Dependencies for verifying a phone-change one-time code. The absence of account,
/// session, origin and id ports is the structural guarantee that this path cannot sign a
/// user in, restore a deletion or mint a bearer.
pub struct VerifyChangeOtp<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub otps: &'a dyn OtpRepository,
    pub rates: &'a dyn RateLimiter,
    pub clock: &'a dyn Clock,
    pub crypto: &'a dyn IdentityCrypto,
    pub rate: RatePolicy,
    pub proof_lifetime: Duration,
}

/// Submitted change-verification inputs. The plaintext `phone`/`code` are reduced to keyed
/// digests inside the transaction and never persisted.
pub struct ChangeVerifyInput<'a> {
    pub phone: &'a str,
    pub code: &'a str,
    pub browser: BindingDigest,
    pub network: IpAddr,
    pub challenge: UserChallengeId,
}

/// Outcome of a change-code verification. Only [`ChangeVerifyResult::Recorded`] persists a
/// proof; every refusal leaves the challenge unspent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeVerifyResult {
    Recorded {
        proof: ChangeProofId,
        binding: OtpBinding,
    },
    Throttled {
        until: OffsetDateTime,
    },
    Expired,
    Exhausted,
    InvalidProof,
    WrongCode,
}

impl VerifyChangeOtp<'_> {
    /// Consume a matching change challenge and persist its bound proof, or commit only a
    /// guess when the code is wrong.
    ///
    /// # Errors
    /// Propagates dependency and clock failures; a refused verification rolls the whole
    /// transaction back so no partial proof or consumption survives.
    pub async fn execute(
        &self,
        input: ChangeVerifyInput<'_>,
    ) -> Result<ChangeVerifyResult, DomainError> {
        let phone = normalize_phone(input.phone)?;
        let digest = self.crypto.lookup_digest(&phone).await?;
        let mut charge = RateCharge {
            subject: digest,
            phone: self.crypto.phone_rate_key(&phone).await?,
            network: self.crypto.network_rate_key(input.network).await?,
            purpose: RatePurpose::Verify,
            now: OffsetDateTime::UNIX_EPOCH,
            policy: self.rate,
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        match self.verify(&mut tx, &input, &mut charge, digest).await {
            Ok(result) => {
                self.uow.commit(tx).await?;
                Ok(result)
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }

    async fn verify(
        &self,
        tx: &mut TxHandle,
        input: &ChangeVerifyInput<'_>,
        charge: &mut RateCharge,
        digest: PhoneDigest,
    ) -> Result<ChangeVerifyResult, DomainError> {
        let record = self.otps.lock_challenge(tx, input.challenge).await?;
        let now = self.clock.now().await?;
        charge.now = now;
        if let RateDecision::WaitUntil(until) = self.rates.charge_pair(tx, charge).await? {
            return Ok(ChangeVerifyResult::Throttled { until });
        }
        let Some(record) = record.filter(|record| record.phone == digest) else {
            return Ok(ChangeVerifyResult::InvalidProof);
        };
        // Change purpose is decided before the code is compared, so a sign-in (or restore)
        // challenge can never be turned into a change proof.
        if !matches!(
            record.binding,
            OtpBinding::OldPhone(_)
                | OtpBinding::NewPhone(_)
                | OtpBinding::ReviewedReplacement { .. }
        ) {
            return Ok(ChangeVerifyResult::InvalidProof);
        }
        match ProofReadiness::check(&record, input.browser, record.binding, now, true) {
            ProofReadiness::Verified => {}
            ProofReadiness::Expired => return Ok(ChangeVerifyResult::Expired),
            ProofReadiness::Exhausted => return Ok(ChangeVerifyResult::Exhausted),
            // A consumed challenge is replay-rejected outright: change has no idempotent
            // re-issue path, and an old proof must never be regenerated.
            ProofReadiness::Used
            | ProofReadiness::Unbound
            | ProofReadiness::Superseded
            | ProofReadiness::Wrong => return Ok(ChangeVerifyResult::InvalidProof),
        }
        let matches = match OtpCode::parse(input.code) {
            Ok(code) => {
                self.crypto
                    .verify_otp(record.id, &record.binding, &code, record.digest)
                    .await?
            }
            Err(_) => false,
        };
        if !matches {
            self.otps
                .record_guess(tx, record.id, record.operation, now)
                .await?;
            if record.attempts_left == 1
                && self
                    .otps
                    .lock_challenge(tx, record.id)
                    .await?
                    .is_some_and(|current| current.attempts_left == 0)
            {
                return Ok(ChangeVerifyResult::Exhausted);
            }
            return Ok(ChangeVerifyResult::WrongCode);
        }
        self.otps
            .consume_challenge(tx, record.id, input.browser, &record.binding, now)
            .await?;
        let expires_at = now
            .checked_add(self.proof_lifetime)
            .filter(|deadline| *deadline > now)
            .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?;
        let proof = ChangeProof {
            id: ChangeProofId::new(*record.digest.as_bytes()),
            binding: record.binding,
            expires_at,
            consumed_at: None,
        };
        self.otps.put_change_proof(tx, &proof).await?;
        Ok(ChangeVerifyResult::Recorded {
            proof: proof.id,
            binding: record.binding,
        })
    }
}
