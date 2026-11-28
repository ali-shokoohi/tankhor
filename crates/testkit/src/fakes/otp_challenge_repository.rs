//! FR-002/Q09: digest-only OTP fake sharing the caller's transactional store.

use super::store::FakeStore;
use admin::{
    domain::otp_state::{OtpBinding, OtpDigest, OtpState},
    ports::otp_challenge_repository::{
        OtpChallengeRepository, OtpCheck, ProviderSlot, SubmissionCategory,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AdminId, ChallengeId},
    ports::unit_of_work::TxHandle,
};

#[derive(Debug, Clone)]
pub struct FakeOtpChallengeRepository {
    store: FakeStore,
}

impl FakeOtpChallengeRepository {
    #[must_use]
    pub const fn new(store: FakeStore) -> Self {
        Self { store }
    }
}
fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}

#[derive(Debug, Clone)]
pub(crate) struct Attempt {
    started: time::OffsetDateTime,
    expires: time::OffsetDateTime,
    terminal: Option<(time::OffsetDateTime, SubmissionCategory)>,
}

#[async_trait::async_trait]
impl OtpChallengeRepository for FakeOtpChallengeRepository {
    async fn begin_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        now: time::OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.store.with_write(tx, |s| {
            let otp = s.admin_otps.get(&id).ok_or_else(denied)?;
            if !otp.is_pending()
                || now < otp.issued_at()
                || now >= otp.expires_at()
                || s.provider_attempts.contains_key(&(id, slot))
            {
                return Err(denied());
            }
            if slot == ProviderSlot::Fallback
                && !matches!(
                    s.provider_attempts
                        .get(&(id, ProviderSlot::Primary))
                        .and_then(|a| a.terminal),
                    Some((
                        _,
                        SubmissionCategory::Unavailable | SubmissionCategory::Unknown
                    ))
                )
            {
                return Err(denied());
            }
            s.provider_attempts.insert(
                (id, slot),
                Attempt {
                    started: now,
                    expires: otp.expires_at(),
                    terminal: None,
                },
            );
            Ok(())
        })
    }
    async fn finish_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        result: SubmissionCategory,
        now: time::OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.store.with_write(tx, |s| {
            let a = s
                .provider_attempts
                .get_mut(&(id, slot))
                .ok_or_else(denied)?;
            if now < a.started || a.terminal.is_some() {
                return Err(denied());
            }
            a.terminal = Some((now, result));
            s.otp_submissions.insert(id, result);
            Ok(())
        })
    }
    async fn clean_delivery(
        &self,
        tx: &mut TxHandle,
        now: time::OffsetDateTime,
        batch: std::num::NonZeroU32,
    ) -> Result<u32, DomainError> {
        self.store.with_write(tx, |s| {
            let due: Vec<_> = s
                .provider_attempts
                .iter()
                .filter(|(_, a)| {
                    a.expires + time::Duration::hours(72) <= now
                        || a.terminal
                            .is_some_and(|(end, _)| end + time::Duration::hours(24) <= now)
                })
                .map(|(key, _)| *key)
                .take(batch.get() as usize)
                .collect();
            for key in &due {
                s.provider_attempts.remove(key);
                s.otp_submissions.remove(&key.0);
            }
            Ok(u32::try_from(due.len()).expect("batch is bounded by u32"))
        })
    }
    async fn next_intent(
        &self,
        tx: &mut TxHandle,
        now: time::OffsetDateTime,
    ) -> Result<Option<admin::ports::otp_challenge_repository::OtpIntent>, DomainError> {
        self.store.with_read(tx, |s| {
            Ok(s.otp_intents
                .values()
                .filter(|w| w.context.created_at <= now && now < w.context.expires_at)
                .min_by_key(|w| (w.context.created_at, w.context.work))
                .cloned())
        })
    }
    async fn take_live_intent(
        &self,
        tx: &mut TxHandle,
        work: ChallengeId,
        now: time::OffsetDateTime,
    ) -> Result<bool, DomainError> {
        self.store.with_write(tx, |s| {
            if s.otp_intents
                .get(&work)
                .is_some_and(|w| w.context.created_at <= now && now < w.context.expires_at)
            {
                s.otp_intents.remove(&work);
                Ok(true)
            } else {
                Ok(false)
            }
        })
    }
    async fn admit(
        &self,
        tx: &mut TxHandle,
        intent: admin::ports::otp_challenge_repository::OtpIntent,
        capacity: std::num::NonZeroU32,
    ) -> Result<admin::ports::otp_challenge_repository::Admission, DomainError> {
        use admin::ports::otp_challenge_repository::Admission;
        self.store.with_write(tx, |s| {
            let c = &intent.context;
            if c.expires_at <= c.created_at || intent.recipient_envelope.expose().is_empty() {
                return Err(DomainError::validation(ErrorCode::InvalidValue));
            }
            s.otp_intents
                .retain(|_, w| w.context.expires_at > c.created_at);
            if s.otp_intents.values().any(|w| {
                w.context.identity == c.identity
                    && w.context.browser == c.browser
                    && w.context.purpose == c.purpose
                    && w.context.predecessor == c.predecessor
            }) {
                return Ok(Admission::Coalesced);
            }
            if s.otp_intents.contains_key(&c.work) {
                return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
            }
            if s.otp_intents.len() >= capacity.get() as usize {
                return Ok(Admission::Full);
            }
            s.otp_intents.insert(c.work, intent);
            Ok(Admission::Stored)
        })
    }
    async fn find_pending_by_binding(
        &self,
        tx: &mut TxHandle,
        binding: OtpBinding,
    ) -> Result<Option<ChallengeId>, DomainError> {
        self.store.with_read(tx, |state| {
            let mut matches = state
                .admin_otps
                .values()
                .filter(|otp| otp.binding() == &binding && otp.is_pending());
            let head = matches.next().map(OtpState::id);
            if matches.next().is_some() {
                return Err(denied());
            }
            Ok(head)
        })
    }
    async fn revoke_all(&self, tx: &mut TxHandle, target: AdminId) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            for otp in state
                .admin_otps
                .values_mut()
                .filter(|otp| otp.binding().target == target)
            {
                otp.revoke();
            }
            Ok(())
        })
    }
    async fn issue(
        &self,
        tx: &mut TxHandle,
        next: OtpState,
        predecessor: Option<ChallengeId>,
    ) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            if state.admin_otps.contains_key(&next.id()) {
                return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
            }
            if !state.admins.contains_key(&next.binding().target) {
                return Err(DomainError::validation(ErrorCode::NotFound));
            }
            let head = state
                .otp_heads
                .values()
                .filter_map(|id| state.admin_otps.get(id))
                .find(|otp| otp.binding() == next.binding())
                .map(OtpState::id);
            if head != predecessor {
                return Err(denied());
            }
            if let Some(id) = predecessor {
                let mut previous = state.admin_otps.get(&id).ok_or_else(denied)?.clone();
                previous.supersede_with(&next)?;
                state.admin_otps.insert(id, previous);
                state.otp_heads.remove(&id);
            } else if next.failed_attempts() != 0 {
                return Err(denied());
            }
            state.otp_heads.insert(next.id(), next.id());
            state.admin_otps.insert(next.id(), next);
            Ok(())
        })
    }
    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<OtpState>, DomainError> {
        self.store
            .with_read(tx, |state| Ok(state.admin_otps.get(&id).cloned()))
    }
    async fn record_failure(&self, tx: &mut TxHandle, check: OtpCheck) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            state
                .admin_otps
                .get_mut(&check.id)
                .ok_or_else(denied)?
                .record_failure(&check.binding, check.expected_failed_attempts, check.now)
        })
    }
    async fn consume_once(
        &self,
        tx: &mut TxHandle,
        check: OtpCheck,
        candidate: OtpDigest,
    ) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            let mut otp = state.admin_otps.get(&check.id).ok_or_else(denied)?.clone();
            if otp.failed_attempts() != check.expected_failed_attempts {
                return Err(denied());
            }
            otp.consume(&check.binding, &candidate, check.now)?;
            state.admin_otps.insert(check.id, otp);
            Ok(())
        })
    }
    async fn record_submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        category: SubmissionCategory,
    ) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            if !state.admin_otps.contains_key(&id) {
                return Err(DomainError::validation(ErrorCode::NotFound));
            }
            state.otp_submissions.insert(id, category);
            Ok(())
        })
    }
    async fn submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<SubmissionCategory>, DomainError> {
        self.store
            .with_read(tx, |state| Ok(state.otp_submissions.get(&id).copied()))
    }
}
