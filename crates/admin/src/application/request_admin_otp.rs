//! FR-002, FR-CON-02, AC-ADM-002, Q09: bounded admin-only OTP transport orchestration.

use crate::{
    domain::{
        auth_state::{AuthPurpose, BindingDigest},
        secrets::SecretBytes,
        security_policy::SecurityPolicy,
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, OtpIntakeContext, ProtectionContext},
        admin_repository::AdminRepository,
        audit_repository::AuditRepository,
        otp_challenge_repository::{Admission, OtpChallengeRepository, OtpIntent},
        rate_limit_repository::{
            RateLimitKey, RateLimitPurpose, RateLimitRepository, RateLimitScope,
        },
        sms_sender::SmsSender,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::ChallengeId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct RequestOtp {
    pub phone: SecretBytes,
    pub browser: BindingDigest,
    /// Keyed network-origin digest from the trusted request context, never raw IP.
    pub origin: BindingDigest,
    pub purpose: AuthPurpose,
    pub predecessor: Option<ChallengeId>,
}

pub struct RequestAdminOtp<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub rates: &'a dyn RateLimitRepository,
    pub otps: &'a dyn OtpChallengeRepository,
    pub audits: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub primary: &'a dyn SmsSender,
    pub secondary: &'a dyn SmsSender,
    pub policy: &'a SecurityPolicy,
}

impl RequestAdminOtp<'_> {
    /// Returns the same empty acknowledgement for eligible, absent and throttled identities.
    /// No proof, credential or session is issued by requesting a code.
    /// # Errors
    /// Rejects malformed input, stale replacement state and sanitized dependency failures.
    pub async fn execute(&self, request: RequestOtp) -> Result<(), DomainError> {
        let phone = normalize_phone(&request.phone)?;
        let identity = self.authenticator.identity_digest(phone.clone()).await?;
        let now = self.clock.now().await?;
        // Use the storage precision before sealing: the worker must reconstruct identical AAD.
        let now = now
            .replace_microsecond(now.microsecond())
            .map_err(|_| invalid())?;
        let expires_at = now
            .checked_add(self.policy.otp_ttl().try_into().map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
        let context = OtpIntakeContext {
            work: self.ids.next_challenge_id().await?,
            identity,
            browser: request.browser,
            purpose: request.purpose,
            predecessor: request.predecessor,
            created_at: now,
            expires_at,
        };
        let recipient_envelope = self
            .authenticator
            .protect(ProtectionContext::OtpRecipient(context.clone()), phone)
            .await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let check = async {
            let subject = self
                .rates
                .increment(
                    &mut tx,
                    RateLimitKey::new(
                        RateLimitScope::Subject,
                        RateLimitPurpose::Send,
                        *context.identity.as_bytes(),
                    ),
                    self.policy.subject_rate_limit(),
                    now,
                )
                .await?;
            let origin = self
                .rates
                .increment(
                    &mut tx,
                    RateLimitKey::new(
                        RateLimitScope::Origin,
                        RateLimitPurpose::Send,
                        *request.origin.as_bytes(),
                    ),
                    self.policy.origin_rate_limit(),
                    now,
                )
                .await?;
            if !subject.allowed || !origin.allowed {
                return Ok(None);
            }
            self.otps
                .admit(
                    &mut tx,
                    OtpIntent {
                        context,
                        recipient_envelope,
                    },
                    self.policy.otp_intake_capacity(),
                )
                .await
                .map(Some)
        }
        .await;
        match check {
            Ok(admission) => {
                self.uow.commit(tx).await?;
                if admission == Some(Admission::Full) {
                    return Err(DomainError::unavailable(ErrorCode::PrerequisiteUnavailable));
                }
                Ok(())
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

pub(super) fn normalize_phone(phone: &SecretBytes) -> Result<SecretBytes, DomainError> {
    let input = std::str::from_utf8(phone.expose()).map_err(|_| invalid())?;
    let normalized: String = input
        .trim()
        .chars()
        .map(|c| match c {
            '۰'..='۹' => {
                char::from(b'0' + u8::try_from(u32::from(c) - u32::from('۰')).unwrap_or(0))
            }
            '٠'..='٩' => {
                char::from(b'0' + u8::try_from(u32::from(c) - u32::from('٠')).unwrap_or(0))
            }
            _ => c,
        })
        .collect();
    let national = normalized
        .strip_prefix("+98")
        .or_else(|| normalized.strip_prefix('0'))
        .ok_or_else(invalid)?;
    if national.len() != 10
        || !national.starts_with('9')
        || !national.bytes().all(|c| c.is_ascii_digit())
    {
        return Err(invalid());
    }
    Ok(SecretBytes::new(format!("+98{national}").into_bytes()))
}
