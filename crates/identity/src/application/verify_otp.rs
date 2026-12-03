//! Verify an end-user SMS code and commit the session and origin together.

use std::net::IpAddr;

use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId},
    locale::{Locale, Theme},
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::{Duration, OffsetDateTime};

use super::restore::LockedRestore;
use crate::{
    domain::{
        analytics::{RESTORED, derive_event_key},
        origin::Origin,
        otp::ProofReadiness,
        phone::normalize_phone,
    },
    ports::{
        AccountRecord, AccountRepository, AccountState, AnalyticsEvent, AnalyticsRepository,
        Bearer, BindingDigest, ChallengeRecord, ChallengeState, IdentityCrypto, OperationKey,
        OriginCategory, OriginDisposition, OriginRepository, OtpBinding, OtpCode, OtpRepository,
        PhoneDigest, PhoneNumber, PhoneRecord, Preferences, RateCharge, RateDecision, RateLimiter,
        RatePolicy, RatePurpose, ResumeAuthority, SessionRecord, SessionRepository, SignedOrigin,
    },
};

pub struct VerifyOtp<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub accounts: &'a dyn AccountRepository,
    pub otps: &'a dyn OtpRepository,
    pub sessions: &'a dyn SessionRepository,
    pub origins: &'a dyn OriginRepository,
    pub rates: &'a dyn RateLimiter,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub crypto: &'a dyn IdentityCrypto,
    pub analytics: &'a dyn AnalyticsRepository,
    pub rate: RatePolicy,
    pub session_lifetime: Duration,
}

pub struct VerifyInput<'a> {
    pub phone: &'a str,
    pub code: &'a str,
    pub browser: BindingDigest,
    pub network: IpAddr,
    pub challenge: UserChallengeId,
    pub operation: OperationKey,
    pub origin: &'a SignedOrigin,
}

#[derive(Debug)]
pub enum VerifyResult {
    Authenticated {
        account: AccountId,
        bearer: Bearer,
        action_key: OperationKey,
        origin: Origin,
    },
    AlreadyCommitted {
        action_key: OperationKey,
    },
    Throttled {
        until: OffsetDateTime,
    },
    Expired,
    Exhausted,
    InvalidProof,
    WrongCode,
}

impl VerifyOtp<'_> {
    /// # Errors
    /// Propagates dependency and commit failures without releasing a bearer.
    pub async fn execute(&self, input: VerifyInput<'_>) -> Result<VerifyResult, DomainError> {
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
        match self
            .verify(&mut tx, &input, &phone, digest, &mut charge)
            .await
        {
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

    /// Records the redacted `account_restored` fact inside the restoring
    /// transaction, keyed off the verify operation so a replay cannot re-open it.
    async fn record_restored(
        &self,
        tx: &mut TxHandle,
        operation: &OperationKey,
        account: AccountId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.analytics
            .record(
                tx,
                derive_event_key(operation, RESTORED),
                now,
                &AnalyticsEvent::AccountRestored { account },
            )
            .await
    }

    async fn verify(
        &self,
        tx: &mut TxHandle,
        input: &VerifyInput<'_>,
        phone: &PhoneNumber,
        digest: PhoneDigest,
        charge: &mut RateCharge,
    ) -> Result<VerifyResult, DomainError> {
        let record = self.otps.lock_challenge(tx, input.challenge).await?;
        let pending = self
            .lock_restore(tx, record.as_ref(), digest, input.browser)
            .await?;
        let now = self.clock.now().await?;
        charge.now = now;
        if let RateDecision::WaitUntil(until) = self.rates.charge_pair(tx, charge).await? {
            return Ok(VerifyResult::Throttled { until });
        }
        let Some(record) = record.filter(|record| record.phone == digest) else {
            return Ok(VerifyResult::InvalidProof);
        };
        if !Self::binding_allowed(&record, pending.as_ref(), now)? {
            return Ok(VerifyResult::InvalidProof);
        }
        let readiness = ProofReadiness::check(&record, input.browser, record.binding, now, true);
        match readiness {
            ProofReadiness::Expired => return Ok(VerifyResult::Expired),
            ProofReadiness::Exhausted => return Ok(VerifyResult::Exhausted),
            ProofReadiness::Verified | ProofReadiness::Used => (),
            _ => return Ok(VerifyResult::InvalidProof),
        }
        let claims = self.crypto.verify_origin(input.origin).await?;
        if claims.browser != input.browser || now >= claims.expires_at {
            return Ok(VerifyResult::InvalidProof);
        }
        if readiness == ProofReadiness::Used {
            let authority = self
                .origins
                .read_resume(tx, claims.origin, claims.browser)
                .await?;
            if !authority.is_some_and(|authority| {
                authority.challenge == input.challenge && authority.operation == input.operation
            }) {
                return Ok(VerifyResult::InvalidProof);
            }
        }
        let matches = match OtpCode::parse(input.code) {
            Ok(code) => {
                self.crypto
                    .verify_otp(record.id, &record.binding, &code, record.digest)
                    .await?
            }
            Err(_) => false,
        };
        if readiness == ProofReadiness::Used {
            return Ok(if matches {
                VerifyResult::AlreadyCommitted {
                    action_key: claims.origin,
                }
            } else {
                VerifyResult::InvalidProof
            });
        }
        if !matches {
            self.otps
                .record_guess(tx, record.id, input.operation, now)
                .await?;
            if record.attempts_left == 1
                && self
                    .otps
                    .lock_challenge(tx, record.id)
                    .await?
                    .is_some_and(|current| current.attempts_left == 0)
            {
                return Ok(VerifyResult::Exhausted);
            }
            return Ok(VerifyResult::WrongCode);
        }
        if let Some(pending) = pending {
            self.otps
                .consume_challenge(tx, record.id, input.browser, &record.binding, now)
                .await?;
            let account = pending.apply(self.accounts, tx, now).await?;
            self.record_restored(tx, &input.operation, account.id, now)
                .await?;
            return self
                .authenticate(tx, input, &account, claims.origin, now, false)
                .await;
        }
        let current = self.accounts.lock_phone(tx, digest).await?;
        if current
            .as_ref()
            .is_some_and(|account| account.state != AccountState::Active)
        {
            return Ok(VerifyResult::InvalidProof);
        }
        self.otps
            .consume_challenge(tx, record.id, input.browser, &record.binding, now)
            .await?;
        let (account, new_account) = match current {
            Some(account) => (account, false),
            None => (self.create_account(tx, phone, digest).await?, true),
        };
        self.authenticate(tx, input, &account, claims.origin, now, new_account)
            .await
    }

    async fn lock_restore(
        &self,
        tx: &mut TxHandle,
        record: Option<&ChallengeRecord>,
        digest: PhoneDigest,
        browser: BindingDigest,
    ) -> Result<Option<LockedRestore>, DomainError> {
        let Some(record) = record.filter(|record| {
            record.phone == digest
                && record.browser == browser
                && record.state == ChallengeState::Pending
        }) else {
            return Ok(None);
        };
        let OtpBinding::PendingRestore(request) = record.binding else {
            return Ok(None);
        };
        LockedRestore::lock(self.accounts, tx, digest, request).await
    }

    fn binding_allowed(
        record: &ChallengeRecord,
        pending: Option<&LockedRestore>,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        match record.binding {
            OtpBinding::SignIn => Ok(true),
            // A spent recovery proof can only reconcile a previously committed operation.
            OtpBinding::PendingRestore(_) if record.state == ChallengeState::Consumed => Ok(true),
            OtpBinding::PendingRestore(_) => {
                pending.map_or(Ok(false), |locked| locked.recoverable(now))
            }
            _ => Ok(false),
        }
    }

    async fn create_account(
        &self,
        tx: &mut TxHandle,
        phone: &PhoneNumber,
        digest: PhoneDigest,
    ) -> Result<AccountRecord, DomainError> {
        let id = self.ids.next_account_id().await?;
        self.accounts
            .resolve_verified_phone(
                tx,
                &AccountRecord {
                    id,
                    phone: PhoneRecord {
                        digest,
                        encrypted: self.crypto.protect_phone(id, phone).await?,
                    },
                    state: AccountState::Active,
                    generation: 0,
                    phone_version: 0,
                    version: 0,
                    preferences: Preferences {
                        locale: Locale::default(),
                        theme: Theme::default(),
                    },
                },
            )
            .await
    }

    async fn authenticate(
        &self,
        tx: &mut TxHandle,
        input: &VerifyInput<'_>,
        account: &AccountRecord,
        origin_key: OperationKey,
        now: OffsetDateTime,
        new_account: bool,
    ) -> Result<VerifyResult, DomainError> {
        let expires_at = now
            .checked_add(self.session_lifetime)
            .filter(|expiry| *expiry > now)
            .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?;
        let id = self.ids.next_user_session_id().await?;
        let bearer = self.crypto.issue_bearer().await?;
        self.sessions
            .insert_session(
                tx,
                &SessionRecord {
                    id,
                    account: account.id,
                    digest: self.crypto.digest_bearer(&bearer).await?,
                    generation: account.generation,
                    issued_at: now,
                    expires_at,
                    revoked_at: None,
                },
            )
            .await?;
        let take = self
            .origins
            .take_origin(
                tx,
                origin_key,
                input.browser,
                OriginDisposition::Resume,
                now,
            )
            .await?;
        let origin = Origin::decode(&take.record.selection)?;
        self.analytics
            .record(
                tx,
                input.operation,
                now,
                &AnalyticsEvent::AuthCompleted {
                    account: account.id,
                    origin: OriginCategory::from(origin.intent()),
                    new_account,
                },
            )
            .await?;
        self.origins
            .record_resume(
                tx,
                origin_key,
                input.browser,
                &ResumeAuthority {
                    account: account.id,
                    challenge: input.challenge,
                    operation: input.operation,
                },
            )
            .await?;
        Ok(VerifyResult::Authenticated {
            account: account.id,
            bearer,
            action_key: take.action_key,
            origin,
        })
    }
}
