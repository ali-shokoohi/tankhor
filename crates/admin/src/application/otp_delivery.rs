//! Worker-side processing of committed OTP intake. A read alone never permits submission.
use super::request_admin_otp::RequestAdminOtp;
use crate::{
    domain::{
        admin_state::AdminState,
        audit::{Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, ReasonCode, Subject},
        auth_state::AuthPurpose,
        otp_state::{OtpBinding, OtpInput, OtpState},
    },
    ports::{
        admin_authenticator::{OtpIntakeContext, ProtectionContext},
        otp_challenge_repository::{OtpIntent, SubmissionCategory},
        sms_sender::{OtpSms, SmsTemplate},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ports::unit_of_work::TransactionMode,
};
use time::OffsetDateTime;

fn eligible(admin: &AdminState, purpose: AuthPurpose, now: OffsetDateTime) -> bool {
    match purpose {
        AuthPurpose::SignIn => admin.is_eligible(),
        AuthPurpose::Maintenance(_) => false,
        AuthPurpose::Enrollment(p) => admin
            .check_enrollment(admin.id(), p, admin.epoch(), now)
            .is_ok(),
    }
}

impl RequestAdminOtp<'_> {
    async fn recipient(
        &self,
        ctx: &OtpIntakeContext,
        envelope: crate::domain::secrets::SecretBytes,
    ) -> Result<crate::domain::secrets::SecretBytes, DomainError> {
        let phone = self
            .authenticator
            .unprotect(ProtectionContext::OtpRecipient(ctx.clone()), envelope)
            .await?;
        if self.authenticator.identity_digest(phone.clone()).await? != ctx.identity {
            return Err(DomainError::unauthorised(ErrorCode::AuthenticationRequired));
        }
        Ok(phone)
    }
    /// Process at most one committed request. A lost or ambiguous issuance commit
    /// never permits the current process to start a provider call.
    /// # Errors
    /// Returns sanitized storage, clock, identity and protection failures.
    pub async fn process_one(&self) -> Result<bool, DomainError> {
        let now = self.clock.now().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let lookup = async {
            let Some(intent) = self.otps.next_intent(&mut tx, now).await? else {
                return Ok(None);
            };
            let admin = self
                .admins
                .find_by_identity(&mut tx, intent.context.identity.clone())
                .await?;
            Ok(Some((intent, admin)))
        }
        .await;
        let result = match lookup {
            Ok(result) => {
                self.uow.commit(tx).await?;
                result
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                return Err(error);
            }
        };
        let Some((intent, admin)) = result else {
            return Ok(false);
        };
        let Some(admin) = admin.filter(|a| eligible(a, intent.context.purpose, now)) else {
            let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
            let taken = match self
                .otps
                .take_live_intent(&mut tx, intent.context.work, self.clock.now().await?)
                .await
            {
                Ok(taken) => taken,
                Err(e) => {
                    self.uow.rollback(tx).await?;
                    return Err(e);
                }
            };
            self.uow.commit(tx).await?;
            return Ok(taken);
        };
        self.issue_and_deliver(intent, admin).await
    }

    async fn issue_and_deliver(
        &self,
        intent: OtpIntent,
        admin: AdminState,
    ) -> Result<bool, DomainError> {
        let ctx = intent.context;
        let phone = self.recipient(&ctx, intent.recipient_envelope).await?;
        let otp = self.authenticator.issue_otp(ctx.work).await?;
        let id = self.ids.next_audit_id().await?;
        let event_key = self.ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let issue = async {
            let locked = self.admins.lock(&mut tx, vec![admin.id()]).await?;
            let now = self.clock.now().await?;
            if !self.otps.take_live_intent(&mut tx, ctx.work, now).await? {
                return Ok(false);
            }
            if locked.as_slice() != std::slice::from_ref(&admin)
                || !eligible(&admin, ctx.purpose, now)
            {
                return Ok(false);
            }
            let binding = OtpBinding {
                target: admin.id(),
                browser: ctx.browser,
                purpose: ctx.purpose,
                epoch: admin.epoch(),
            };
            let failed_attempts = if let Some(previous) = ctx.predecessor {
                let Some(old) = self.otps.lock(&mut tx, previous).await? else {
                    return Ok(false);
                };
                if !old.is_pending()
                    || old.binding() != &binding
                    || old.failed_attempts() >= old.max_attempts()
                {
                    return Ok(false);
                }
                old.failed_attempts()
            } else {
                0
            };
            let state = OtpState::try_from(OtpInput {
                id: ctx.work,
                binding,
                digest: otp.digest,
                issued_at: now,
                expires_at: ctx.expires_at,
                failed_attempts,
                max_attempts: self
                    .policy
                    .otp_max_attempts()
                    .get()
                    .try_into()
                    .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
            })?;
            self.otps.issue(&mut tx, state, ctx.predecessor).await?;
            self.audits
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id,
                        event_key,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::OtpRequested),
                        subject: Some(Subject::Admin(admin.id())),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::Authentication),
                        metadata: AuditMetadata::None,
                    })?,
                )
                .await?;
            Ok(true)
        }
        .await;
        let permitted = match issue {
            Ok(v) => {
                self.uow.commit(tx).await?;
                v
            }
            Err(e) => {
                self.uow.rollback(tx).await?;
                return Err(e);
            }
        };
        if !permitted || self.clock.now().await? >= ctx.expires_at {
            return Ok(false);
        }
        self.submit_committed(OtpSms {
            challenge: ctx.work,
            recipient: phone,
            code: otp.code,
            template: SmsTemplate::AdminOtp,
            expires_at: ctx.expires_at,
        })
        .await?;
        Ok(true)
    }

    async fn submit_committed(&self, sms: OtpSms) -> Result<(), DomainError> {
        let challenge = sms.challenge;
        let primary = self.primary.send_otp(sms.clone()).await;
        let outcome = if matches!(
            primary,
            SubmissionCategory::Unknown | SubmissionCategory::Unavailable
        ) && self.clock.now().await? < sms.expires_at
        {
            let secondary = self.secondary.send_otp(sms).await;
            if primary == SubmissionCategory::Unknown && secondary != SubmissionCategory::Accepted {
                SubmissionCategory::Unknown
            } else {
                secondary
            }
        } else {
            primary
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        if let Err(e) = self
            .otps
            .record_submission(&mut tx, challenge, outcome)
            .await
        {
            self.uow.rollback(tx).await?;
            return Err(e);
        }
        self.uow.commit(tx).await
    }
}
