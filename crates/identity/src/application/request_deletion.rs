//! Review and freeze identity deletion terms using server-supplied disclosure evidence.

use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{SettingRecord, SettingsRepository},
};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    ids::{AccountId, UserSessionId, VersionId},
    ports::{
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

use crate::{
    application::access::CurrentAccount,
    domain::deletion::{DeletionTerms, RecoveryDays},
    ports::{
        AccountRecord, AccountState, AnalyticsEvent, AnalyticsRepository, Bearer, FrozenDeletion,
        OperationKey, OtpRepository, SessionRecord, Tokens,
    },
};

/// Quote supplied by a trusted caller, never deserialized from a browser form.
#[derive(Debug, Clone, Copy)]
pub struct DisclosureQuote {
    pub account: AccountId,
    pub amount: Tokens,
    pub decision: OperationKey,
}

#[derive(Debug, Clone)]
pub struct ReviewedDeletion {
    reviewer: UserSessionId,
    account: AccountId,
    terms: DeletionTerms,
}

impl ReviewedDeletion {
    #[must_use]
    pub const fn amount(&self) -> Tokens {
        self.terms.amount()
    }

    #[must_use]
    pub const fn deadline(&self) -> OffsetDateTime {
        self.terms.deadline()
    }
}

#[derive(Debug)]
pub enum Disclosure {
    Denied,
    Unavailable,
    Reviewed(ReviewedDeletion),
}

#[derive(Debug)]
pub enum Confirmation {
    Denied,
    Unavailable,
    Cancelled,
    ReviewAgain(ReviewedDeletion),
    Confirmed(FrozenDeletion),
}

pub struct RequestDeletion<'a> {
    pub access: CurrentAccount<'a>,
    pub settings: &'a dyn SettingsRepository,
    pub otps: &'a dyn OtpRepository,
    pub ids: &'a dyn IdGenerator,
    pub analytics: &'a dyn AnalyticsRepository,
    pub review_lifetime: Duration,
}

impl RequestDeletion<'_> {
    /// Read the current published terms for this reviewer.
    ///
    /// # Errors
    /// Propagates repository, clock and invalid-policy errors without changing state.
    pub async fn review(
        &self,
        bearer: &Bearer,
        quote: Option<DisclosureQuote>,
    ) -> Result<Disclosure, DomainError> {
        let mut tx = self.access.uow.begin(TransactionMode::ReadOnly).await?;
        let Some((session, account)) = self.identity(&mut tx, bearer).await? else {
            return Ok(Disclosure::Denied);
        };
        let setting = self
            .settings
            .get(&mut tx, SettingKey::AccountRecoveryDays)
            .await?;
        let now = self.access.clock.now().await?;
        if !active(&session, &account, now) {
            return Ok(Disclosure::Denied);
        }
        let Some(quote) = quote.filter(|q| q.account == account.id) else {
            return Ok(Disclosure::Unavailable);
        };
        let Some(policy) = setting.as_ref().map(policy).transpose()? else {
            return Ok(Disclosure::Unavailable);
        };
        Ok(Disclosure::Reviewed(
            self.terms(&session, &account, policy, quote, now)?,
        ))
    }

    /// Freeze exactly the terms accepted by the reviewer and revoke pre-deletion authority.
    ///
    /// # Errors
    /// Propagates transaction failures, including an unacknowledged commit. Retry with the
    /// same reviewer, review and operation key to reconcile an already-committed request.
    pub async fn confirm(
        &self,
        bearer: &Bearer,
        review: &ReviewedDeletion,
        quote: Option<DisclosureQuote>,
        operation: OperationKey,
        consent: bool,
    ) -> Result<Confirmation, DomainError> {
        if !consent {
            return Ok(Confirmation::Cancelled);
        }
        let Some(quote) = quote else {
            return Ok(Confirmation::Unavailable);
        };
        let mut tx = self.access.uow.begin(TransactionMode::ReadWrite).await?;
        let Some((session, account)) = self.identity(&mut tx, bearer).await? else {
            return Ok(Confirmation::Denied);
        };
        if session.id != review.reviewer
            || account.id != review.account
            || quote.account != account.id
        {
            return Ok(Confirmation::Denied);
        }
        if let AccountState::PendingDeletion(request) = account.state {
            let frozen = self
                .access
                .accounts
                .lock_pending_deletion(&mut tx, request)
                .await?;
            let now = self.access.clock.now().await?;
            return Ok(frozen
                .filter(|f| {
                    f.account == account.id
                        && f.operation == operation
                        && f.deadline == review.deadline()
                        && f.disclosed == review.amount()
                        && session.revoked_at == Some(f.accepted_at)
                        && session.issued_at <= now
                        && now < session.expires_at
                        && session.generation.checked_add(1) == Some(account.generation)
                })
                .map_or(Confirmation::Denied, Confirmation::Confirmed));
        }
        let records = self
            .settings
            .lock(&mut tx, vec![SettingKey::AccountRecoveryDays])
            .await?;
        let now = self.access.clock.now().await?;
        if !active(&session, &account, now) {
            return Ok(Confirmation::Denied);
        }
        let Some(policy) = records.first().map(policy).transpose()? else {
            return Ok(Confirmation::Unavailable);
        };
        if !review
            .terms
            .is_current(&account, policy.1, quote.amount, quote.decision, now)
        {
            return Ok(Confirmation::ReviewAgain(
                self.terms(&session, &account, policy, quote, now)?,
            ));
        }
        let id = self.ids.next_deletion_request_id().await?;
        let (frozen, _) = review.terms.freeze(&account, id, operation, now)?;
        self.access
            .accounts
            .freeze_deletion(&mut tx, &frozen, account.version)
            .await?;
        self.access
            .sessions
            .invalidate_sessions(&mut tx, account.id, now)
            .await?;
        self.otps
            .invalidate_phone_proofs(&mut tx, account.id, account.phone.digest)
            .await?;
        self.analytics
            .record(
                &mut tx,
                operation,
                now,
                &AnalyticsEvent::AccountDeletionRequested {
                    account: account.id,
                    disclosed: quote.amount,
                },
            )
            .await?;
        self.access.uow.commit(tx).await?;
        Ok(Confirmation::Confirmed(frozen))
    }

    async fn identity(
        &self,
        tx: &mut TxHandle,
        bearer: &Bearer,
    ) -> Result<Option<(SessionRecord, AccountRecord)>, DomainError> {
        let digest = self.access.crypto.digest_bearer(bearer).await?;
        let Some(session) = self.access.sessions.find_session(tx, digest).await? else {
            return Ok(None);
        };
        Ok(self
            .access
            .accounts
            .lock_account(tx, session.account)
            .await?
            .map(|account| (session, account)))
    }

    fn terms(
        &self,
        session: &SessionRecord,
        account: &AccountRecord,
        policy: (RecoveryDays, VersionId),
        quote: DisclosureQuote,
        now: OffsetDateTime,
    ) -> Result<ReviewedDeletion, DomainError> {
        Ok(ReviewedDeletion {
            reviewer: session.id,
            account: account.id,
            terms: DeletionTerms::review(
                account,
                policy.0,
                policy.1,
                quote.amount,
                quote.decision,
                now,
                self.review_lifetime,
            )?,
        })
    }
}

fn active(session: &SessionRecord, account: &AccountRecord, now: OffsetDateTime) -> bool {
    session.revoked_at.is_none()
        && session.issued_at <= now
        && now < session.expires_at
        && account.state == AccountState::Active
        && account.generation == session.generation
}

fn policy(record: &SettingRecord) -> Result<(RecoveryDays, VersionId), DomainError> {
    let invalid = || {
        DomainError::new(
            ErrorCategory::Unavailable,
            ErrorCode::PrerequisiteUnavailable,
        )
    };
    let version = record.version();
    let SettingValue::Number(days) = version.value() else {
        return Err(invalid());
    };
    if version.key() != SettingKey::AccountRecoveryDays {
        return Err(invalid());
    }
    Ok((
        RecoveryDays::try_new((*days).try_into().map_err(|_| invalid())?)?,
        version.version(),
    ))
}
