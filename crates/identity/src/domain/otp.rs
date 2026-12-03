use std::num::NonZeroU32;

use kernel::error::{DomainError, ErrorCode};
use time::{Duration, OffsetDateTime};

use crate::ports::{
    BindingDigest, ChallengeRecord, ChallengeState, OtpBinding, ProviderSlot, RatePolicy,
    SubmissionOutcome,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtpPolicy {
    ttl: Duration,
    cooldown: Duration,
    attempts: NonZeroU32,
    send: RatePolicy,
    verify: RatePolicy,
}

impl OtpPolicy {
    /// # Errors
    /// Rejects zero or negative intervals, or cooldown beyond code expiry.
    pub fn new(
        ttl: Duration,
        cooldown: Duration,
        attempts: NonZeroU32,
        send: RatePolicy,
        verify: RatePolicy,
    ) -> Result<Self, DomainError> {
        if !cooldown.is_positive()
            || cooldown > ttl
            || !send.window.is_positive()
            || !verify.window.is_positive()
        {
            return Err(invalid());
        }
        Ok(Self {
            ttl,
            cooldown,
            attempts,
            send,
            verify,
        })
    }

    /// Returns (expiry, resend-not-before) in that order.
    ///
    /// # Errors
    /// Refuses timestamp overflow.
    pub fn deadlines(
        self,
        now: OffsetDateTime,
    ) -> Result<(OffsetDateTime, OffsetDateTime), DomainError> {
        Ok((deadline(now, self.ttl)?, deadline(now, self.cooldown)?))
    }

    #[must_use]
    pub const fn attempts(self) -> NonZeroU32 {
        self.attempts
    }

    #[must_use]
    pub const fn send(self) -> RatePolicy {
        self.send
    }

    #[must_use]
    pub const fn verify(self) -> RatePolicy {
        self.verify
    }
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

fn deadline(now: OffsetDateTime, interval: Duration) -> Result<OffsetDateTime, DomainError> {
    now.checked_add(interval).ok_or_else(invalid)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    count: u32,
    ends_at: OffsetDateTime,
}

impl Window {
    /// Charge the current fixed window; equality starts a new window.
    ///
    /// # Errors
    /// Refuses invalid intervals or timestamp overflow.
    pub fn charge(
        current: Option<Self>,
        now: OffsetDateTime,
        duration: Duration,
        limit: NonZeroU32,
    ) -> Result<(Self, Option<OffsetDateTime>), DomainError> {
        if !duration.is_positive() {
            return Err(invalid());
        }
        if let Some(mut window) = current.filter(|window| now < window.ends_at) {
            let wait = (window.count >= limit.get()).then_some(window.ends_at);
            window.count = window.count.saturating_add(1);
            return Ok((window, wait));
        }
        Ok((
            Self {
                count: 1,
                ends_at: deadline(now, duration)?,
            },
            None,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofReadiness {
    Unbound,
    Expired,
    Used,
    Superseded,
    Exhausted,
    Wrong,
    Verified,
}

impl ProofReadiness {
    /// Classifies a check under the lock; only the crypto port compares the code.
    #[must_use]
    pub fn check(
        record: &ChallengeRecord,
        browser: BindingDigest,
        binding: OtpBinding,
        now: OffsetDateTime,
        digest_matches: bool,
    ) -> Self {
        if browser != record.browser || binding != record.binding {
            return Self::Unbound;
        }
        match record.state {
            ChallengeState::Consumed => Self::Used,
            ChallengeState::Superseded => Self::Superseded,
            ChallengeState::Pending if now >= record.expires_at => Self::Expired,
            ChallengeState::Pending if record.attempts_left == 0 => Self::Exhausted,
            ChallengeState::Pending if !digest_matches => Self::Wrong,
            ChallengeState::Pending => Self::Verified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchStep {
    CodeEntry,
    TrySecondary,
    OfferResend,
}

impl DispatchStep {
    #[must_use]
    pub fn after(
        slot: ProviderSlot,
        outcome: SubmissionOutcome,
        now: OffsetDateTime,
        expires: OffsetDateTime,
    ) -> Self {
        if now >= expires {
            return Self::OfferResend;
        }
        match (slot, outcome) {
            (_, SubmissionOutcome::Accepted | SubmissionOutcome::Unknown) => Self::CodeEntry,
            (ProviderSlot::Primary, _) => Self::TrySecondary,
            (ProviderSlot::Secondary, _) => Self::OfferResend,
        }
    }
}
