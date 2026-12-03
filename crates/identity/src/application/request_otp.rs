//! Admit one browser-bound OTP send and record provider dispositions.

use std::net::IpAddr;

use kernel::{
    error::{DomainError, ErrorCode},
    ids::UserChallengeId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::OffsetDateTime;

use crate::{
    domain::{
        analytics::{DISPATCH_PRIMARY, DISPATCH_SECONDARY, derive_event_key},
        otp::{DispatchStep, OtpPolicy},
        phone,
    },
    ports::{
        AccountRepository, AccountState, AnalyticsEvent, AnalyticsRepository, AuthFailure,
        BindingDigest, ChallengeRecord, ChallengeState, DispatchState, IdentityCrypto,
        OperationKey, OtpBinding, OtpRepository, PhoneDigest, PhoneNumber, ProviderSlot,
        RateCharge, RateDecision, RateLimiter, RatePurpose, SendInspection, SmsSender,
        SubmissionOutcome, UserOtpSms,
    },
};

pub struct RequestOtp<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub accounts: &'a dyn AccountRepository,
    pub otps: &'a dyn OtpRepository,
    pub rates: &'a dyn RateLimiter,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub crypto: &'a dyn IdentityCrypto,
    pub analytics: &'a dyn AnalyticsRepository,
    pub primary: &'a dyn SmsSender,
    pub secondary: &'a dyn SmsSender,
    pub policy: OtpPolicy,
}

pub struct SendRequest<'a> {
    pub phone: &'a str,
    pub browser: BindingDigest,
    pub operation: OperationKey,
    /// Canonical network origin established at the trusted ingress boundary.
    pub network: IpAddr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendStep {
    EnterCode,
    InFlight,
    Uncertain,
    RetryOrCancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendResult {
    WaitUntil(OffsetDateTime),
    Challenge {
        id: UserChallengeId,
        expires_at: OffsetDateTime,
        resend_at: OffsetDateTime,
        step: SendStep,
    },
}

enum Admission {
    Respond(SendResult),
    Submit(Box<ChallengeRecord>, UserOtpSms),
}

/// Purpose-aware change issuance: the binding (role + reviewed scope) is supplied by the
/// authorized ceremony. Unlike sign-in, no account is looked up or locked by phone — a
/// replacement claimant need not possess the lost number to receive the new-number proof.
#[derive(Debug)]
pub struct ChangeSendRequest<'a> {
    pub phone: &'a str,
    pub browser: BindingDigest,
    pub operation: OperationKey,
    pub network: IpAddr,
    pub binding: OtpBinding,
}

/// Everything the shared admission step needs once the phone and rate keys are derived.
struct Issuance {
    browser: BindingDigest,
    operation: OperationKey,
    charge: RateCharge,
    digest: PhoneDigest,
    binding: OtpBinding,
    phone: PhoneNumber,
}

impl RequestOtp<'_> {
    /// # Errors
    /// Rejects invalid input or a mismatched operation key, or propagates a dependency failure.
    /// After lost commit acknowledgement, use the original key to observe the recorded slot.
    pub async fn execute(&self, input: SendRequest<'_>) -> Result<SendResult, DomainError> {
        let phone = phone::normalize_phone(input.phone)?;
        let digest = self.crypto.lookup_digest(&phone).await?;
        let mut charge = RateCharge {
            subject: digest,
            phone: self.crypto.phone_rate_key(&phone).await?,
            network: self.crypto.network_rate_key(input.network).await?,
            purpose: RatePurpose::Send,
            now: OffsetDateTime::UNIX_EPOCH,
            policy: self.policy.send(),
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        // Use the same lock as verification and lifecycle changes before sampling time.
        let admission = async {
            let account = self.accounts.lock_phone(&mut tx, digest).await?;
            let binding = match account.map(|account| account.state) {
                Some(AccountState::PendingDeletion(request)) => OtpBinding::PendingRestore(request),
                _ => OtpBinding::SignIn,
            };
            charge.now = self.clock.now().await?;
            match self
                .otps
                .inspect_send(&mut tx, input.operation, digest, input.browser, &binding)
                .await?
            {
                SendInspection::Existing(record) => self
                    .observe(&mut tx, &record, charge.now)
                    .await
                    .map(Admission::Respond),
                SendInspection::New {
                    resend_at: Some(until),
                } if charge.now < until => Ok(Admission::Respond(SendResult::WaitUntil(until))),
                SendInspection::New { .. } => {
                    self.admit(
                        &mut tx,
                        Issuance {
                            browser: input.browser,
                            operation: input.operation,
                            charge,
                            digest,
                            binding,
                            phone,
                        },
                    )
                    .await
                }
            }
        }
        .await;
        match finish(self.uow, tx, admission).await? {
            Admission::Respond(result) => Ok(result),
            Admission::Submit(challenge, message) => self.submit(&challenge, message).await,
        }
    }

    /// Issue a change-purpose challenge with an explicit binding and the same budgets as
    /// sign-in, then dispatch exactly like [`RequestOtp::execute`].
    ///
    /// # Errors
    /// Rejects invalid input or propagates a dependency failure; after a lost commit
    /// acknowledgement, use the original key to observe the recorded slot.
    pub async fn execute_change(
        &self,
        input: ChangeSendRequest<'_>,
    ) -> Result<SendResult, DomainError> {
        let phone = phone::normalize_phone(input.phone)?;
        let digest = self.crypto.lookup_digest(&phone).await?;
        let mut charge = RateCharge {
            subject: digest,
            phone: self.crypto.phone_rate_key(&phone).await?,
            network: self.crypto.network_rate_key(input.network).await?,
            purpose: RatePurpose::Send,
            now: OffsetDateTime::UNIX_EPOCH,
            policy: self.policy.send(),
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let admission = async {
            charge.now = self.clock.now().await?;
            match self
                .otps
                .inspect_send(
                    &mut tx,
                    input.operation,
                    digest,
                    input.browser,
                    &input.binding,
                )
                .await?
            {
                SendInspection::Existing(record) => self
                    .observe(&mut tx, &record, charge.now)
                    .await
                    .map(Admission::Respond),
                SendInspection::New {
                    resend_at: Some(until),
                } if charge.now < until => Ok(Admission::Respond(SendResult::WaitUntil(until))),
                SendInspection::New { .. } => {
                    self.admit(
                        &mut tx,
                        Issuance {
                            browser: input.browser,
                            operation: input.operation,
                            charge,
                            digest,
                            binding: input.binding,
                            phone,
                        },
                    )
                    .await
                }
            }
        }
        .await;
        match finish(self.uow, tx, admission).await? {
            Admission::Respond(result) => Ok(result),
            Admission::Submit(challenge, message) => self.submit(&challenge, message).await,
        }
    }

    async fn admit(&self, tx: &mut TxHandle, issuance: Issuance) -> Result<Admission, DomainError> {
        let Issuance {
            browser,
            operation,
            charge,
            digest,
            binding,
            phone,
        } = issuance;
        if let RateDecision::WaitUntil(until) = self.rates.charge_pair(tx, &charge).await? {
            return Ok(Admission::Respond(SendResult::WaitUntil(until)));
        }
        let (expires_at, resend_at) = self.policy.deadlines(charge.now)?;
        let id = self.ids.next_user_challenge_id().await?;
        let code = self.crypto.issue_otp().await?;
        let record = ChallengeRecord {
            id,
            phone: digest,
            browser,
            binding,
            digest: self.crypto.digest_otp(id, &binding, &code).await?,
            expires_at,
            resend_at,
            attempts_left: self.policy.attempts().get(),
            state: ChallengeState::Pending,
            operation,
        };
        let saved = self.otps.issue_challenge(tx, &record, charge.now).await?;
        if saved.id != record.id {
            return self
                .observe(tx, &saved, charge.now)
                .await
                .map(Admission::Respond);
        }
        if !self
            .otps
            .reserve_dispatch(tx, record.id, ProviderSlot::Primary, charge.now)
            .await?
        {
            return Err(DomainError::conflict(ErrorCode::StaleRevision));
        }
        let message = UserOtpSms {
            challenge: saved.id,
            recipient: phone,
            code,
            expires_at: saved.expires_at,
        };
        Ok(Admission::Submit(Box::new(saved), message))
    }

    async fn observe(
        &self,
        tx: &mut TxHandle,
        record: &ChallengeRecord,
        now: OffsetDateTime,
    ) -> Result<SendResult, DomainError> {
        if now >= record.expires_at || record.state != ChallengeState::Pending {
            return Ok(result(record, SendStep::RetryOrCancel));
        }
        let primary = self
            .otps
            .dispatch_state(tx, record.id, ProviderSlot::Primary)
            .await?;
        let step = match primary {
            Some(DispatchState::Recorded(
                SubmissionOutcome::Rejected | SubmissionOutcome::Unavailable,
            )) => {
                match self
                    .otps
                    .dispatch_state(tx, record.id, ProviderSlot::Secondary)
                    .await?
                {
                    Some(DispatchState::Recorded(outcome)) => {
                        presentation(ProviderSlot::Secondary, outcome, now, record.expires_at)
                    }
                    _ => SendStep::InFlight,
                }
            }
            Some(DispatchState::Recorded(outcome)) => {
                presentation(ProviderSlot::Primary, outcome, now, record.expires_at)
            }
            _ => SendStep::InFlight,
        };
        Ok(result(record, step))
    }

    async fn submit(
        &self,
        challenge: &ChallengeRecord,
        message: UserOtpSms,
    ) -> Result<SendResult, DomainError> {
        let outcome = self.primary.send_otp(message.clone()).await;
        let first = self
            .record(challenge, ProviderSlot::Primary, outcome)
            .await?;
        if first != SendStep::InFlight {
            return Ok(result(challenge, first));
        }
        let outcome = self.secondary.send_otp(message).await;
        let second = self
            .record(challenge, ProviderSlot::Secondary, outcome)
            .await?;
        Ok(result(challenge, second))
    }

    async fn record(
        &self,
        challenge: &ChallengeRecord,
        slot: ProviderSlot,
        outcome: SubmissionOutcome,
    ) -> Result<SendStep, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let step = async {
            self.otps
                .record_dispatch(&mut tx, challenge.id, slot, outcome)
                .await?;
            let now = self.clock.now().await?;
            let (tag, event) = match outcome {
                SubmissionOutcome::Accepted => (
                    dispatch_tag(slot),
                    AnalyticsEvent::AuthCodeSent { provider: slot },
                ),
                SubmissionOutcome::Rejected => (
                    dispatch_tag(slot),
                    AnalyticsEvent::AuthCodeFailed {
                        provider: slot,
                        reason: AuthFailure::Rejected,
                    },
                ),
                SubmissionOutcome::Unavailable => (
                    dispatch_tag(slot),
                    AnalyticsEvent::AuthCodeFailed {
                        provider: slot,
                        reason: AuthFailure::Unavailable,
                    },
                ),
                SubmissionOutcome::Unknown => (
                    dispatch_tag(slot),
                    AnalyticsEvent::AuthCodeFailed {
                        provider: slot,
                        reason: AuthFailure::Unknown,
                    },
                ),
            };
            self.analytics
                .record(
                    &mut tx,
                    derive_event_key(&challenge.operation, tag),
                    now,
                    &event,
                )
                .await?;
            if DispatchStep::after(slot, outcome, now, challenge.expires_at)
                == DispatchStep::TrySecondary
            {
                if self
                    .otps
                    .reserve_dispatch(&mut tx, challenge.id, ProviderSlot::Secondary, now)
                    .await?
                {
                    return Ok(SendStep::InFlight);
                }
                return Ok(SendStep::RetryOrCancel);
            }
            Ok(presentation(slot, outcome, now, challenge.expires_at))
        }
        .await;
        finish(self.uow, tx, step).await
    }
}

const fn dispatch_tag(slot: ProviderSlot) -> u8 {
    match slot {
        ProviderSlot::Primary => DISPATCH_PRIMARY,
        ProviderSlot::Secondary => DISPATCH_SECONDARY,
    }
}

fn result(record: &ChallengeRecord, step: SendStep) -> SendResult {
    SendResult::Challenge {
        id: record.id,
        expires_at: record.expires_at,
        resend_at: record.resend_at,
        step,
    }
}

fn presentation(
    slot: ProviderSlot,
    outcome: SubmissionOutcome,
    now: OffsetDateTime,
    expires: OffsetDateTime,
) -> SendStep {
    match DispatchStep::after(slot, outcome, now, expires) {
        DispatchStep::CodeEntry if outcome == SubmissionOutcome::Unknown => SendStep::Uncertain,
        DispatchStep::CodeEntry => SendStep::EnterCode,
        DispatchStep::TrySecondary | DispatchStep::OfferResend => SendStep::RetryOrCancel,
    }
}

async fn finish<T>(
    uow: &dyn UnitOfWork,
    tx: TxHandle,
    value: Result<T, DomainError>,
) -> Result<T, DomainError> {
    match value {
        Ok(value) => {
            uow.commit(tx).await?;
            Ok(value)
        }
        Err(error) => {
            uow.rollback(tx).await?;
            Err(error)
        }
    }
}
