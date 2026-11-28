//! FR-002, FR-CON-02, Q09: digest-only OTP persistence under the caller's `UoW`.

use crate::domain::otp_state::{OtpBinding, OtpDigest, OtpState};
use kernel::{
    error::DomainError,
    ids::{AdminId, ChallengeId},
    ports::unit_of_work::TxHandle,
};
use time::OffsetDateTime;

/// Pre-eligibility request. The envelope contains only the canonical recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpIntent {
    pub context: super::admin_authenticator::OtpIntakeContext,
    pub recipient_envelope: crate::domain::secrets::SecretBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Stored,
    Coalesced,
    Full,
}

/// Safe transport outcome only: neither delivery nor identity verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionCategory {
    Accepted,
    Rejected,
    Unavailable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProviderSlot {
    Primary,
    Fallback,
}

/// Conditional snapshot and complete binding, without a raw OTP or identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpCheck {
    pub id: ChallengeId,
    pub binding: OtpBinding,
    pub expected_failed_attempts: u32,
    pub now: OffsetDateTime,
}

/// All operations use the supplied transaction, never independently commit.
/// Issue atomically supersedes the exact predecessor for the same target/browser/
/// purpose/epoch, carrying forward its failure count and attempt limit. Reject
/// missing/wrong/stale predecessors and duplicate IDs without partial mutation.
/// A predecessor is mandatory when that binding already has a challenge.
/// Transport retries update submission category only, never digest, expiry or budgets.
#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait OtpChallengeRepository: Send + Sync {
    /// Reserve one provider submission for a live challenge before external I/O.
    async fn begin_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    /// Finalize only an existing attempt; late completions cannot recreate records.
    async fn finish_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        result: SubmissionCategory,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    /// Unlink due operational outcomes in a bounded transaction.
    async fn clean_delivery(
        &self,
        tx: &mut TxHandle,
        now: OffsetDateTime,
        batch: std::num::NonZeroU32,
    ) -> Result<u32, DomainError>;
    /// Discover one live candidate without granting permission to send.
    async fn next_intent(
        &self,
        tx: &mut TxHandle,
        now: OffsetDateTime,
    ) -> Result<Option<OtpIntent>, DomainError>;
    /// Remove a live candidate in the caller's issuance transaction. Only a
    /// confirmed commit of that transaction can consume the send permit.
    async fn take_live_intent(
        &self,
        tx: &mut TxHandle,
        work: ChallengeId,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError>;
    /// Atomically bound outstanding work and coalesce equivalent pending requests
    /// without refreshing their expiry. The caller owns the transaction.
    async fn admit(
        &self,
        tx: &mut TxHandle,
        intent: OtpIntent,
        capacity: std::num::NonZeroU32,
    ) -> Result<Admission, DomainError>;
    /// Resolve the unique nonterminal head for an independently verified binding.
    /// Expired/exhausted heads remain discoverable for budget-preserving resends.
    /// Ambiguous bindings fail closed; verification still checks time and attempts.
    async fn find_pending_by_binding(
        &self,
        tx: &mut TxHandle,
        binding: OtpBinding,
    ) -> Result<Option<ChallengeId>, DomainError>;
    /// Invalidate all persisted pending challenges for this target, across browser,
    /// purpose and epoch bindings, in the caller transaction. Idempotent; preserve
    /// terminal history, challenge heads, failure counts and rate-limit budgets.
    async fn revoke_all(&self, tx: &mut TxHandle, target: AdminId) -> Result<(), DomainError>;
    async fn issue(
        &self,
        tx: &mut TxHandle,
        state: OtpState,
        predecessor: Option<ChallengeId>,
    ) -> Result<(), DomainError>;
    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<OtpState>, DomainError>;
    /// Increment exactly once under expected-count CAS, only for a live binding.
    async fn record_failure(&self, tx: &mut TxHandle, check: OtpCheck) -> Result<(), DomainError>;
    /// Consume only a matching digest/live binding and expected count. Invalid
    /// candidates never consume; failure budgets use `record_failure` explicitly.
    async fn consume_once(
        &self,
        tx: &mut TxHandle,
        check: OtpCheck,
        candidate: OtpDigest,
    ) -> Result<(), DomainError>;
    async fn record_submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        category: SubmissionCategory,
    ) -> Result<(), DomainError>;
    async fn submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<SubmissionCategory>, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::{MockOtpChallengeRepository, OtpChallengeRepository, OtpCheck, SubmissionCategory};
    use crate::domain::{
        admin_state::SecurityEpoch,
        auth_state::{AuthPurpose, BindingDigest},
        otp_state::{OtpBinding, OtpDigest, OtpInput, OtpState},
    };
    use kernel::{
        ids::{AdminId, ChallengeId},
        ports::unit_of_work::{StoreId, TransactionMode, TxHandle},
    };
    use std::str::FromStr;
    use time::{Duration, OffsetDateTime};

    #[tokio::test]
    async fn otp_challenge_repository_port_is_mockable() {
        let id = ChallengeId::from_str("019a53a0-0000-7000-8000-000000000001").unwrap();
        let binding = OtpBinding {
            target: AdminId::from_str("019a53a0-0000-7000-8000-000000000002").unwrap(),
            browser: BindingDigest::new([3; 32]),
            purpose: AuthPurpose::SignIn,
            epoch: SecurityEpoch::new(1),
        };
        let now = OffsetDateTime::UNIX_EPOCH;
        let state = OtpState::try_from(OtpInput {
            id,
            binding: binding.clone(),
            digest: OtpDigest::new([4; 32]),
            issued_at: now,
            expires_at: now + Duration::MINUTE,
            max_attempts: 3,
            failed_attempts: 0,
        })
        .unwrap();
        let check = OtpCheck {
            id,
            binding,
            expected_failed_attempts: 0,
            now,
        };
        let mut mock = MockOtpChallengeRepository::new();
        mock.expect_issue().times(1).returning(|_, _, _| Ok(()));
        let loaded = state.clone();
        mock.expect_lock()
            .times(1)
            .returning(move |_, _| Ok(Some(loaded.clone())));
        mock.expect_record_failure()
            .times(1)
            .returning(|_, _| Ok(()));
        mock.expect_consume_once()
            .times(1)
            .returning(|_, _, _| Ok(()));
        mock.expect_record_submission()
            .times(1)
            .returning(|_, _, _| Ok(()));
        mock.expect_submission()
            .times(1)
            .returning(|_, _| Ok(Some(SubmissionCategory::Unknown)));
        let port: &dyn OtpChallengeRepository = &mock;
        let mut tx = TxHandle::new(StoreId::new(), TransactionMode::ReadWrite, ());
        port.issue(&mut tx, state.clone(), None).await.unwrap();
        assert_eq!(port.lock(&mut tx, id).await.unwrap(), Some(state.clone()));
        port.record_failure(&mut tx, check.clone()).await.unwrap();
        port.consume_once(&mut tx, check.clone(), OtpDigest::new([4; 32]))
            .await
            .unwrap();
        port.record_submission(&mut tx, id, SubmissionCategory::Unknown)
            .await
            .unwrap();
        assert_eq!(
            port.submission(&mut tx, id).await.unwrap(),
            Some(SubmissionCategory::Unknown)
        );
        assert!(!format!("{state:?} {check:?}").contains("04040404"));
        assert_eq!(state.expires_at(), now + Duration::MINUTE);
        assert_eq!(
            [
                SubmissionCategory::Accepted,
                SubmissionCategory::Rejected,
                SubmissionCategory::Unavailable,
                SubmissionCategory::Unknown
            ]
            .len(),
            4
        );
    }
}
