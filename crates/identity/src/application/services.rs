//! Shared dependencies for constructing the end-user application services.

use std::sync::Arc;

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

use super::{
    access::CurrentAccount, origins::OriginFlows, request_otp::RequestOtp, verify_otp::VerifyOtp,
};
use crate::{
    domain::otp::OtpPolicy,
    ports::{
        AccountRepository, AccountState, AnalyticsRepository, Bearer, BindingDigest,
        EncryptedPhone, IdentityAuditRepository, IdentityCrypto, OperationKey, OriginRepository,
        OtpRepository, PhoneDigest, PhoneNumber, RateLimiter, SessionRepository, SignedOrigin,
        SmsSender,
    },
};

#[derive(Clone)]
pub struct IdentityServices {
    pub uow: Arc<dyn UnitOfWork>,
    pub accounts: Arc<dyn AccountRepository>,
    pub otps: Arc<dyn OtpRepository>,
    pub sessions: Arc<dyn SessionRepository>,
    pub origins: Arc<dyn OriginRepository>,
    pub rates: Arc<dyn RateLimiter>,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub crypto: Arc<dyn IdentityCrypto>,
    pub audit: Arc<dyn IdentityAuditRepository>,
    pub analytics: Arc<dyn AnalyticsRepository>,
    pub primary: Arc<dyn SmsSender>,
    pub secondary: Arc<dyn SmsSender>,
    pub otp_policy: OtpPolicy,
    pub session_lifetime: Duration,
    pub origin_lifetime: Duration,
    /// Freshness window of a verified change proof (drivers fix ten minutes).
    pub proof_lifetime: Duration,
    /// Freshness window of a reviewed support approval (drivers fix twenty-four hours).
    pub approval_lifetime: Duration,
}

/// Live phone-change facts for one authenticated bearer. Version fences come from the
/// locked account; preferences are carried so a re-render needs no second read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeContext {
    pub account: AccountId,
    pub version: u64,
    pub phone_version: u64,
    pub phone: PhoneDigest,
    pub locale: Locale,
    pub theme: Theme,
}

impl IdentityServices {
    #[must_use]
    pub fn access(&self) -> CurrentAccount<'_> {
        CurrentAccount {
            uow: &*self.uow,
            accounts: &*self.accounts,
            sessions: &*self.sessions,
            clock: &*self.clock,
            crypto: &*self.crypto,
        }
    }

    #[must_use]
    pub fn origins(&self) -> OriginFlows<'_> {
        OriginFlows {
            uow: &*self.uow,
            origins: &*self.origins,
            analytics: &*self.analytics,
            clock: &*self.clock,
            crypto: &*self.crypto,
        }
    }

    #[must_use]
    pub fn request_otp(&self) -> RequestOtp<'_> {
        RequestOtp {
            uow: &*self.uow,
            accounts: &*self.accounts,
            otps: &*self.otps,
            rates: &*self.rates,
            clock: &*self.clock,
            ids: &*self.ids,
            crypto: &*self.crypto,
            analytics: &*self.analytics,
            primary: &*self.primary,
            secondary: &*self.secondary,
            policy: self.otp_policy,
        }
    }

    #[must_use]
    pub fn verify_otp(&self) -> VerifyOtp<'_> {
        VerifyOtp {
            uow: &*self.uow,
            accounts: &*self.accounts,
            otps: &*self.otps,
            sessions: &*self.sessions,
            origins: &*self.origins,
            rates: &*self.rates,
            clock: &*self.clock,
            ids: &*self.ids,
            crypto: &*self.crypto,
            analytics: &*self.analytics,
            rate: self.otp_policy.verify(),
            session_lifetime: self.session_lifetime,
        }
    }

    /// # Errors
    /// Returns a crypto service failure.
    pub async fn browser_nonce(&self) -> Result<Bearer, DomainError> {
        self.crypto.issue_bearer().await
    }

    /// # Errors
    /// Returns a crypto service failure.
    pub async fn csrf_token(&self, flow: &Bearer) -> Result<[u8; 32], DomainError> {
        self.crypto.browser_csrf(flow).await
    }

    /// # Errors
    /// Returns a crypto service failure.
    pub async fn browser_binding(
        &self,
        browser: &Bearer,
        tab: &Bearer,
    ) -> Result<BindingDigest, DomainError> {
        self.crypto.bind_browser_flow(browser, tab).await
    }

    /// # Errors
    /// Refuses an invalid, expired or cross-browser reference.
    pub async fn check_origin(
        &self,
        binding: BindingDigest,
        reference: &SignedOrigin,
    ) -> Result<(), DomainError> {
        let claims = self.crypto.verify_origin(reference).await?;
        if claims.browser != binding || self.clock.now().await? >= claims.expires_at {
            return Err(DomainError::unauthorised(ErrorCode::AuthenticationRequired));
        }
        Ok(())
    }

    /// # Errors
    /// Returns a crypto service failure.
    pub async fn verification_key(
        &self,
        binding: BindingDigest,
        challenge: UserChallengeId,
        nonce: OperationKey,
        submitted: &str,
    ) -> Result<OperationKey, DomainError> {
        self.crypto
            .verification_key(binding, challenge, nonce, submitted)
            .await
    }

    /// # Errors
    /// Returns an encryption failure.
    pub async fn seal_flow_phone(
        &self,
        binding: BindingDigest,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError> {
        self.crypto.seal_flow_phone(binding, phone).await
    }

    /// # Errors
    /// Refuses an invalid envelope or one issued for a different flow.
    pub async fn open_flow_phone(
        &self,
        binding: BindingDigest,
        sealed: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError> {
        self.crypto.open_flow_phone(binding, sealed).await
    }

    /// # Errors
    /// Returns a clock failure.
    pub async fn retry_seconds(&self, until: OffsetDateTime) -> Result<i64, DomainError> {
        let remaining = (until - self.clock.now().await?).max(Duration::ZERO);
        Ok(remaining.whole_seconds() + i64::from(remaining.subsec_nanoseconds() != 0))
    }

    /// Live phone-change facts for the presenting bearer; `None` for an invalid, expired
    /// or revoked session, or a non-active account.
    ///
    /// # Errors
    /// Propagates dependency failures without granting any change authority.
    pub async fn change_context(
        &self,
        bearer: &Bearer,
    ) -> Result<Option<ChangeContext>, DomainError> {
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let outcome = self.change_inside(&mut tx, bearer).await;
        self.uow.commit(tx).await?;
        outcome
    }

    async fn change_inside(
        &self,
        tx: &mut TxHandle,
        bearer: &Bearer,
    ) -> Result<Option<ChangeContext>, DomainError> {
        let digest = self.crypto.digest_bearer(bearer).await?;
        let Some(session) = self.sessions.find_session(tx, digest).await? else {
            return Ok(None);
        };
        let Some(account) = self.accounts.lock_account(tx, session.account).await? else {
            return Ok(None);
        };
        let now = self.clock.now().await?;
        Ok((session.revoked_at.is_none()
            && session.issued_at <= now
            && now < session.expires_at
            && account.state == AccountState::Active
            && account.generation == session.generation)
            .then_some(ChangeContext {
                account: account.id,
                version: account.version,
                phone_version: account.phone_version,
                phone: account.phone.digest,
                locale: account.preferences.locale,
                theme: account.preferences.theme,
            }))
    }

    /// The live account currently bound to the declared old number, for reviewed support
    /// requests driven by a claimant who holds no end-user session. The decisive phone lock
    /// runs inside a write transaction that is immediately rolled back; it serializes the
    /// later issuance without retaining any change.
    ///
    /// # Errors
    /// Propagates dependency or normalization failures; no match yields `None`.
    pub async fn support_context(
        &self,
        old_phone: &str,
    ) -> Result<Option<(AccountId, u64, PhoneDigest)>, DomainError> {
        let number = crate::domain::phone::normalize_phone(old_phone)?;
        let digest = self.crypto.lookup_digest(&number).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let outcome = match self.accounts.lock_phone(&mut tx, digest).await? {
            Some(record) if record.state == AccountState::Active => {
                Some((record.id, record.phone_version, digest))
            }
            _ => None,
        };
        self.uow.rollback(tx).await?;
        Ok(outcome)
    }
}
