//! Isolated, grant-bound phone verification. No ordinary account lookup or session issue.
use super::{request_admin_otp::normalize_phone, verify_admin_otp::PrimaryProof};
use crate::{
    domain::{
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
        auth_state::{AuthBinding, AuthInput, AuthPurpose, AuthStage, AuthState, BindingDigest},
        otp_state::{OtpBinding, OtpInput, OtpState},
        secrets::SecretBytes,
        security_policy::SecurityPolicy,
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, TokenPurpose},
        admin_repository::{AdminRepository, RestoreClaim},
        audit_repository::AuditRepository,
        otp_challenge_repository::{OtpChallengeRepository, OtpCheck},
        rate_limit_repository::{
            RateLimitKey, RateLimitPurpose, RateLimitRepository, RateLimitScope,
        },
        session_store::{PendingRecord, SessionStore},
        sms_sender::{OtpSms, SmsSender, SmsTemplate},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::ChallengeId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use time::OffsetDateTime;

fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}
/// Construct only at the private composition boundary from the independent recovery record.
pub struct ProtectedMaintenanceSender<'a> {
    contact: RestoreClaim,
    destination: SecretBytes,
    transport: &'a dyn SmsSender,
}
impl<'a> ProtectedMaintenanceSender<'a> {
    #[must_use]
    pub const fn new(
        contact: RestoreClaim,
        destination: SecretBytes,
        transport: &'a dyn SmsSender,
    ) -> Self {
        Self {
            contact,
            destination,
            transport,
        }
    }
    fn check(&self, claim: &RestoreClaim) -> Result<(), DomainError> {
        if &self.contact == claim {
            Ok(())
        } else {
            Err(denied())
        }
    }
}
pub struct MaintenanceOtp<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub otps: &'a dyn OtpChallengeRepository,
    pub rates: &'a dyn RateLimitRepository,
    pub sessions: &'a dyn SessionStore,
    pub audits: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub policy: &'a SecurityPolicy,
    pub sender: &'a ProtectedMaintenanceSender<'a>,
}
impl MaintenanceOtp<'_> {
    async fn authorize(
        &self,
        tx: &mut TxHandle,
        c: &RestoreClaim,
        browser: &BindingDigest,
        now: OffsetDateTime,
    ) -> Result<OtpBinding, DomainError> {
        if self
            .admins
            .live_restore_grant(tx, c.approval, c.target, now)
            .await?
            != *c
        {
            return Err(denied());
        }
        let admin = self.admins.get(tx, c.target).await?.ok_or_else(denied)?;
        Ok(OtpBinding {
            target: c.target,
            browser: browser.clone(),
            purpose: AuthPurpose::Maintenance(c.approval),
            epoch: admin.epoch(),
        })
    }
    async fn charge(
        &self,
        c: &RestoreClaim,
        origin: &BindingDigest,
        purpose: RateLimitPurpose,
    ) -> Result<(), DomainError> {
        self.sender.check(c)?;
        let phone = normalize_phone(&self.sender.destination)?;
        let subject = self.authenticator.identity_digest(phone).await?;
        let now = self.clock.now().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let a = self
                .rates
                .increment(
                    &mut tx,
                    RateLimitKey::new(RateLimitScope::Subject, purpose, *subject.as_bytes()),
                    self.policy.subject_rate_limit(),
                    now,
                )
                .await?;
            let b = self
                .rates
                .increment(
                    &mut tx,
                    RateLimitKey::new(RateLimitScope::Origin, purpose, *origin.as_bytes()),
                    self.policy.origin_rate_limit(),
                    now,
                )
                .await?;
            Ok(a.allowed && b.allowed)
        }
        .await;
        let allowed = self.end(tx, result).await?;
        if allowed { Ok(()) } else { Err(denied()) }
    }
    async fn end<T>(&self, tx: TxHandle, result: Result<T, DomainError>) -> Result<T, DomainError> {
        match result {
            Ok(v) => {
                self.uow.commit(tx).await?;
                Ok(v)
            }
            Err(e) => {
                self.uow.rollback(tx).await?;
                Err(e)
            }
        }
    }
    async fn audit(
        &self,
        tx: &mut TxHandle,
        c: &RestoreClaim,
        at: OffsetDateTime,
        action: AuditAction,
    ) -> Result<(), DomainError> {
        let id = self.ids.next_audit_id().await?;
        self.audits
            .append(
                tx,
                AuditEntry::try_from(AuditInput {
                    id,
                    event_key: id,
                    actor: Some(Actor::Admin(c.target)),
                    action: Some(action),
                    subject: Some(Subject::Admin(c.target)),
                    occurred_at: Some(at),
                    reason: Some(ReasonCode::Authentication),
                    metadata: AuditMetadata::None,
                })?,
            )
            .await
    }
    /// # Errors
    /// Refuses unmatched contact, stale grant, exhausted budgets or uncertain issuance.
    pub async fn request(
        &self,
        c: &RestoreClaim,
        browser: BindingDigest,
        origin: BindingDigest,
        previous: Option<ChallengeId>,
    ) -> Result<(), DomainError> {
        self.charge(c, &origin, RateLimitPurpose::Send).await?;
        let id = self.ids.next_challenge_id().await?;
        let issued = self.authenticator.issue_otp(id).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let work = async {
            let now = self.clock.now().await?;
            let binding = self.authorize(&mut tx, c, &browser, now).await?;
            let failures = if let Some(prev) = previous {
                let old = self.otps.lock(&mut tx, prev).await?.ok_or_else(denied)?;
                if !old.is_pending()
                    || old.binding() != &binding
                    || old.failed_attempts() >= old.max_attempts()
                {
                    return Err(denied());
                }
                old.failed_attempts()
            } else {
                0
            };
            let expires_at = now
                .checked_add(self.policy.otp_ttl().try_into().map_err(|_| denied())?)
                .ok_or_else(denied)?
                .min(c.expires_at);
            self.otps
                .issue(
                    &mut tx,
                    OtpState::try_from(OtpInput {
                        id,
                        binding,
                        digest: issued.digest,
                        issued_at: now,
                        expires_at,
                        failed_attempts: failures,
                        max_attempts: self
                            .policy
                            .otp_max_attempts()
                            .get()
                            .try_into()
                            .map_err(|_| denied())?,
                    })?,
                    previous,
                )
                .await?;
            self.audit(&mut tx, c, now, AuditAction::OtpRequested)
                .await?;
            Ok(expires_at)
        }
        .await;
        let expires_at = self.end(tx, work).await?;
        if self.clock.now().await? >= expires_at {
            return Err(denied());
        }
        let category = self
            .sender
            .transport
            .send_otp(OtpSms {
                challenge: id,
                recipient: normalize_phone(&self.sender.destination)?,
                code: issued.code,
                template: SmsTemplate::AdminOtp,
                expires_at,
            })
            .await;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = self.otps.record_submission(&mut tx, id, category).await;
        self.end(tx, result).await
    }
    /// # Errors
    /// Requires a live challenge and grant bound to this browser and target epoch.
    pub async fn verify(
        &self,
        c: &RestoreClaim,
        browser: BindingDigest,
        origin: BindingDigest,
        code: SecretBytes,
    ) -> Result<PrimaryProof, DomainError> {
        self.charge(c, &origin, RateLimitPurpose::Verify).await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let read = async {
            let now = self.clock.now().await?;
            let binding = self.authorize(&mut tx, c, &browser, now).await?;
            let id = self
                .otps
                .find_pending_by_binding(&mut tx, binding.clone())
                .await?
                .ok_or_else(denied)?;
            let state = self.otps.lock(&mut tx, id).await?.ok_or_else(denied)?;
            state
                .clone()
                .record_failure(&binding, state.failed_attempts(), now)?;
            Ok(state)
        }
        .await;
        let otp = self.end(tx, read).await?;
        let valid = self
            .authenticator
            .verify_otp(otp.id(), code, otp.digest().clone())
            .await?;
        let token = if valid {
            let t = self
                .authenticator
                .issue_token(TokenPurpose::PrimaryProof)
                .await?;
            Some((
                self.authenticator
                    .token_digest(TokenPurpose::PrimaryProof, t.clone())
                    .await?,
                t,
            ))
        } else {
            None
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let now = self.clock.now().await?;
            let binding = self.authorize(&mut tx, c, &browser, now).await?;
            if otp.binding() != &binding
                || self.otps.lock(&mut tx, otp.id()).await?.as_ref() != Some(&otp)
            {
                return Err(denied());
            }
            let check = OtpCheck {
                id: otp.id(),
                binding,
                expected_failed_attempts: otp.failed_attempts(),
                now,
            };
            let Some((reference, token)) = token else {
                self.otps.record_failure(&mut tx, check).await?;
                return Ok(None);
            };
            self.otps
                .consume_once(&mut tx, check, otp.digest().clone())
                .await?;
            let binding = AuthBinding {
                browser,
                target: c.target,
                session: self.ids.next_session_id().await?,
                epoch: otp.binding().epoch,
                purpose: otp.binding().purpose,
                stage: AuthStage::PrimaryVerified,
                credential_revision: None,
            };
            let expires_at = now
                .checked_add(
                    self.policy
                        .primary_proof_ttl()
                        .try_into()
                        .map_err(|_| denied())?,
                )
                .ok_or_else(denied)?
                .min(c.expires_at);
            let state = AuthState::try_from(AuthInput {
                id: self.ids.next_challenge_id().await?,
                binding: binding.clone(),
                created_at: now,
                primary_verified_at: Some(now),
                expires_at,
            })?;
            self.sessions
                .create_pending(&mut tx, PendingRecord::new(reference, state, None, None)?)
                .await?;
            self.audit(&mut tx, c, now, AuditAction::PrimaryVerified)
                .await?;
            Ok(Some(PrimaryProof { token, binding }))
        }
        .await;
        self.end(tx, result).await?.ok_or_else(denied)
    }
}
