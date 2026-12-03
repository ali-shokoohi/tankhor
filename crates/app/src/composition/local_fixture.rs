//! Explicit, process-local debug fixture. Setup exercises the same enrollment services as HTTP.
use super::{
    AccessComposition, CompositionError, FoundationComposition, debug_fake_policy,
    fake_access_with_clock,
};
use admin::{
    application::{
        bootstrap_admin::{BootstrapAdmin, BootstrapAdminInput, OperatorContext},
        enrollment::{
            BeginTotpEnrollment, BeginTotpEnrollmentInput, FinishTotpEnrollment,
            FinishTotpEnrollmentInput,
        },
        request_admin_otp::{RequestAdminOtp, RequestOtp},
        seed_foundation::{SeedFoundation, SeedFoundationInput},
        sign_out::SignOut,
        verify_admin_otp::{BrowserVerifyOtp, VerifyAdminOtp},
    },
    domain::{admin_state::EnrollmentPurpose, auth_state::AuthPurpose, secrets::SecretBytes},
    ports::{
        admin_authenticator::TokenPurpose, otp_challenge_repository::SubmissionCategory,
        session_store::PendingCheck,
    },
};
use kernel::{error::DomainError, ids::AdminId};
use std::sync::Arc;
use web::console::ConsoleServices;

pub(crate) struct IdentitySmsFixture {
    pub socket: std::path::PathBuf,
    pub primary: identity::ports::SubmissionOutcome,
    pub secondary: identity::ports::SubmissionOutcome,
}

impl IdentitySmsFixture {
    #[expect(
        clippy::verbose_bit_mask,
        reason = "Unix group and other permission bits"
    )]
    pub(crate) fn from_env(socket: std::ffi::OsString) -> Result<Self, CompositionError> {
        use identity::ports::SubmissionOutcome;
        use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
        let invalid = || CompositionError::InvalidAccessConfiguration;
        let outcome = |name| match std::env::var(name).as_deref() {
            Ok("accepted") => Ok(SubmissionOutcome::Accepted),
            Ok("unavailable") => Ok(SubmissionOutcome::Unavailable),
            Ok("unknown") => Ok(SubmissionOutcome::Unknown),
            _ => Err(invalid()),
        };
        let socket = std::path::PathBuf::from(socket);
        let parent = socket
            .parent()
            .filter(|path| path.is_absolute())
            .ok_or_else(invalid)?;
        if !std::fs::symlink_metadata(&socket).is_ok_and(|metadata| {
            metadata.file_type().is_socket() && metadata.permissions().mode() & 0o077 == 0
        }) || !std::fs::symlink_metadata(parent)
            .is_ok_and(|metadata| metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0)
        {
            return Err(invalid());
        }
        Ok(Self {
            socket,
            primary: outcome("TANKHOR_FIXTURE_IDENTITY_PRIMARY")?,
            secondary: outcome("TANKHOR_FIXTURE_IDENTITY_SECONDARY")?,
        })
    }
}

pub(crate) async fn compose_enrolled_fixture(
    operator: AdminId,
    enroll_totp: bool,
) -> Result<(FoundationComposition, AccessComposition), CompositionError> {
    let now = time::macros::datetime!(2026-01-01 00:00 UTC);
    let clock = Arc::new(testkit::fakes::clock::FixedClock::new(now));
    let access = fake_access_with_clock(
        debug_fake_policy()?,
        clock.clone(),
        vec![SubmissionCategory::Accepted; 5],
    );
    let s = access.services();
    initialize(&s, operator, now, enroll_totp)
        .await
        .map_err(|_| CompositionError::InvalidAccessConfiguration)?;
    clock.advance(time::Duration::seconds(30));
    let health_probe = Arc::new(testkit::fakes::health_probe::FakeHealthProbe::new(
        access.store().clone(),
    ));
    Ok((FoundationComposition { health_probe }, access))
}

async fn initialize(
    s: &ConsoleServices,
    operator: AdminId,
    now: time::OffsetDateTime,
    enroll_totp: bool,
) -> Result<(), DomainError> {
    SeedFoundation {
        uow: &*s.uow,
        settings: &*s.settings,
        flags: &*s.flags,
        audit: &*s.audit,
        clock: &*s.clock,
        ids: &*s.ids,
    }
    .execute(SeedFoundationInput {
        system: operator,
        operation: s.ids.next_audit_id().await?,
    })
    .await?;
    let phone = SecretBytes::new(b"+989120000001".to_vec());
    BootstrapAdmin {
        uow: &*s.uow,
        admins: &*s.admins,
        audit: &*s.audit,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute(BootstrapAdminInput {
        operator: OperatorContext::new(operator, true),
        phone: phone.clone(),
    })
    .await?;
    if enroll_totp {
        enroll(s, phone, now).await?;
    }
    Ok(())
}

async fn enroll(
    s: &ConsoleServices,
    phone: SecretBytes,
    now: time::OffsetDateTime,
) -> Result<(), DomainError> {
    let auth = &*s.authenticator;
    let browser_token = auth.issue_token(TokenPurpose::Browser).await?;
    let browser = auth
        .token_digest(TokenPurpose::Browser, browser_token)
        .await?;
    let origin = auth
        .network_origin_digest(std::net::Ipv4Addr::LOCALHOST.into())
        .await?;
    let purpose = AuthPurpose::Enrollment(EnrollmentPurpose::Addition);
    let otp = RequestAdminOtp {
        uow: &*s.uow,
        admins: &*s.admins,
        rates: &*s.rates,
        otps: &*s.otps,
        audits: &*s.audit,
        authenticator: auth,
        clock: &*s.clock,
        ids: &*s.ids,
        primary: &*s.primary_sms,
        secondary: &*s.secondary_sms,
        policy: &s.policy,
    };
    otp.execute(RequestOtp {
        phone: phone.clone(),
        browser: browser.clone(),
        origin: origin.clone(),
        purpose,
        predecessor: None,
    })
    .await?;
    otp.process_one().await?;
    let primary = VerifyAdminOtp {
        uow: &*s.uow,
        admins: &*s.admins,
        rates: &*s.rates,
        otps: &*s.otps,
        sessions: &*s.sessions,
        audits: &*s.audit,
        authenticator: auth,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute_browser(BrowserVerifyOtp {
        phone,
        browser,
        origin,
        purpose,
        code: SecretBytes::new(b"987001".to_vec()),
    })
    .await?;
    confirm(s, primary, now).await
}

async fn confirm(
    s: &ConsoleServices,
    primary: admin::application::verify_admin_otp::PrimaryProof,
    now: time::OffsetDateTime,
) -> Result<(), DomainError> {
    let auth = &*s.authenticator;
    let proof = PendingCheck {
        reference: auth
            .token_digest(TokenPurpose::PrimaryProof, primary.token)
            .await?,
        binding: primary.binding,
        now,
    };
    let started = BeginTotpEnrollment {
        uow: &*s.uow,
        admins: &*s.admins,
        sessions: &*s.sessions,
        audit: &*s.audit,
        authenticator: auth,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute(BeginTotpEnrollmentInput {
        proof,
        predecessor: None,
    })
    .await?;
    let proof = PendingCheck {
        reference: auth
            .token_digest(TokenPurpose::Ceremony, started.token)
            .await?,
        binding: started.binding,
        now,
    };
    let done = FinishTotpEnrollment {
        uow: &*s.uow,
        admins: &*s.admins,
        credentials: &*s.credentials,
        sessions: &*s.sessions,
        audit: &*s.audit,
        authenticator: auth,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute(FinishTotpEnrollmentInput {
        proof,
        credential: started.credential,
        code: SecretBytes::new(b"654321".to_vec()),
    })
    .await?;
    SignOut {
        uow: &*s.uow,
        admins: &*s.admins,
        sessions: &*s.sessions,
        authenticator: auth,
        clock: &*s.clock,
    }
    .execute(done.token)
    .await
}
