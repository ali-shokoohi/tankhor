//! Capture a typed origin, cancel to its previous selection, or read a committed handoff.

use kernel::{
    error::{DomainError, ErrorCode},
    ids::AccountId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};
use time::{Duration, OffsetDateTime};

use crate::{
    application::access::CurrentAccount,
    domain::{
        analytics::{CANCELLED, derive_event_key},
        origin::{Effect, Intent, Origin, OriginGuard, PriorSelection},
    },
    ports::{
        AnalyticsEvent, AnalyticsRepository, Bearer, BindingDigest, IdentityCrypto, OperationKey,
        OriginCategory, OriginClaims, OriginDisposition, OriginRecord, OriginRepository,
        OriginTake, SignedOrigin,
    },
};

pub struct OriginFlows<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub origins: &'a dyn OriginRepository,
    pub analytics: &'a dyn AnalyticsRepository,
    pub clock: &'a dyn Clock,
    pub crypto: &'a dyn IdentityCrypto,
}

/// The destination owns keyed deduplication and must reauthorise any mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub account: AccountId,
    pub action_key: OperationKey,
    pub intent: Intent,
    pub effect: Effect,
}

impl OriginFlows<'_> {
    /// Store the initiating screen's selection under a fresh, authenticated reference.
    ///
    /// # Errors
    /// Refuses invalid lifetime or selection and propagates storage or signing failures.
    pub async fn capture(
        &self,
        browser_and_flow: BindingDigest,
        origin: &Origin,
        lifetime: Duration,
    ) -> Result<SignedOrigin, DomainError> {
        let selection = origin.encode()?;
        let now = self.clock.now().await?;
        let expires_at = now
            .checked_add(lifetime)
            .filter(|expires_at| *expires_at > now)
            .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?;
        let key = OperationKey::new(*self.crypto.issue_bearer().await?.expose());
        let claims = OriginClaims {
            origin: key,
            browser: browser_and_flow,
            expires_at,
        };
        let signed = self.crypto.sign_origin(&claims).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        self.origins
            .put_origin(
                &mut tx,
                &OriginRecord {
                    key,
                    browser: browser_and_flow,
                    expires_at,
                    selection,
                },
            )
            .await?;
        self.analytics
            .record(
                &mut tx,
                key,
                now,
                &AnalyticsEvent::AuthPromptShown {
                    origin: OriginCategory::from(origin.intent()),
                },
            )
            .await?;
        self.uow.commit(tx).await?;
        Ok(signed)
    }

    /// Consume only the cancellation disposition and return the preceding selection.
    ///
    /// # Errors
    /// Refuses invalid, expired or previously resumed references or a failed commit.
    pub async fn cancel(
        &self,
        browser_and_flow: BindingDigest,
        reference: &SignedOrigin,
    ) -> Result<PriorSelection, DomainError> {
        let claims = self.bound_claims(browser_and_flow, reference).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let now = self.clock.now().await?;
        OriginGuard::fresh(Some(claims), claims.origin, browser_and_flow, None, now)?;
        let take = self
            .origins
            .take_origin(
                &mut tx,
                claims.origin,
                browser_and_flow,
                OriginDisposition::Cancel,
                now,
            )
            .await?;
        let origin = decode_take(&take, claims, OriginDisposition::Cancel, now)?;
        self.analytics
            .record(
                &mut tx,
                derive_event_key(&claims.origin, CANCELLED),
                now,
                &AnalyticsEvent::AuthCancelled {
                    origin: OriginCategory::from(origin.intent()),
                },
            )
            .await?;
        let prior = origin.cancel().clone();
        self.uow.commit(tx).await?;
        Ok(prior)
    }

    /// Read the already-committed handoff for the current authenticated subject.
    /// `permits` is a destination-owned visibility and purpose check; it does not apply effects.
    ///
    /// # Errors
    /// Refuses an invalid context, expired handoff, mismatched subject or denied destination.
    pub async fn resume(
        &self,
        access: &CurrentAccount<'_>,
        browser_and_flow: BindingDigest,
        reference: &SignedOrigin,
        bearer: &Bearer,
        permits: impl FnOnce(AccountId, &Intent, Effect) -> bool,
    ) -> Result<Handoff, DomainError> {
        let claims = self.bound_claims(browser_and_flow, reference).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let account = access
            .in_transaction(&mut tx, bearer)
            .await?
            .ok_or_else(denied)?
            .account;
        let take = self
            .origins
            .read_disposition(&mut tx, claims.origin, browser_and_flow)
            .await?
            .ok_or_else(denied)?;
        let authority = self
            .origins
            .read_resume(&mut tx, claims.origin, browser_and_flow)
            .await?
            .filter(|authority| authority.account == account)
            .ok_or_else(denied)?;
        let origin = decode_take(
            &take,
            claims,
            OriginDisposition::Resume,
            self.clock.now().await?,
        )?;
        let (intent, effect) = origin.resume();
        if !permits(authority.account, intent, effect) {
            return Err(denied());
        }
        Ok(Handoff {
            account,
            action_key: take.action_key,
            intent: intent.clone(),
            effect,
        })
    }

    async fn bound_claims(
        &self,
        browser_and_flow: BindingDigest,
        reference: &SignedOrigin,
    ) -> Result<OriginClaims, DomainError> {
        let claims = self.crypto.verify_origin(reference).await?;
        if claims.browser != browser_and_flow {
            return Err(denied());
        }
        Ok(claims)
    }
}

fn decode_take(
    take: &OriginTake,
    claims: OriginClaims,
    disposition: OriginDisposition,
    now: OffsetDateTime,
) -> Result<Origin, DomainError> {
    let record = &take.record;
    if take.disposition != disposition
        || record.key != claims.origin
        || record.browser != claims.browser
        || now >= claims.expires_at
        || now >= record.expires_at
    {
        return Err(denied());
    }
    Origin::decode(&record.selection)
}

fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}
