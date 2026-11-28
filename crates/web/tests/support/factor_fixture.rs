//! Test-only driver for enrollment and sign-in using the normal application services.
use super::Fixture;
use admin::{
    application::{
        enrollment::{
            BeginTotpEnrollment, BeginTotpEnrollmentInput, FinishTotpEnrollment,
            FinishTotpEnrollmentInput,
        },
        request_admin_otp::{RequestAdminOtp, RequestOtp},
        sign_out::SignOut,
        verify_admin_otp::{BrowserVerifyOtp, VerifyAdminOtp},
    },
    domain::{
        admin_state::{AdminState, Eligibility, EnrollmentPurpose, SecurityEpoch},
        auth_state::{AuthPurpose, BindingDigest},
        secrets::SecretBytes,
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, TokenPurpose},
        session_store::PendingCheck,
    },
};
use kernel::ports::clock::Clock;

pub struct Primary {
    pub proof: String,
    pub browser: String,
    pub check: PendingCheck,
}

pub fn otp_service(f: &Fixture) -> RequestAdminOtp<'_> {
    let s = &f.services;
    RequestAdminOtp {
        uow: &*s.uow,
        admins: &*s.admins,
        rates: &*s.rates,
        otps: &*s.otps,
        audits: &*s.audit,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
        ids: &*s.ids,
        primary: &*s.primary_sms,
        secondary: &*s.secondary_sms,
        policy: &s.policy,
    }
}

async fn primary(f: &Fixture, purpose: AuthPurpose) -> Primary {
    let s = &f.services;
    let auth = f.authenticator.as_ref();
    let browser = auth.issue_token(TokenPurpose::Browser).await.unwrap();
    let binding = auth
        .token_digest(TokenPurpose::Browser, browser.clone())
        .await
        .unwrap();
    let origin = BindingDigest::new([8; 32]);
    let phone = SecretBytes::new(b"+989120000001".to_vec());
    otp_service(f)
        .execute(RequestOtp {
            phone: phone.clone(),
            purpose,
            browser: binding.clone(),
            origin: origin.clone(),
            predecessor: None,
        })
        .await
        .unwrap();
    assert!(otp_service(f).process_one().await.unwrap());
    let sms = f.sms.captured().pop().unwrap();
    let issued = VerifyAdminOtp {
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
        purpose,
        browser: binding,
        origin,
        code: sms.code,
    })
    .await
    .unwrap();
    let reference = auth
        .token_digest(TokenPurpose::PrimaryProof, issued.token.clone())
        .await
        .unwrap();
    Primary {
        proof: String::from_utf8(issued.token.expose().to_vec()).unwrap(),
        browser: String::from_utf8(browser.expose().to_vec()).unwrap(),
        check: PendingCheck {
            reference,
            binding: issued.binding,
            now: f.clock.now().await.unwrap(),
        },
    }
}

pub async fn enrollment(f: &Fixture) -> Primary {
    let now = time::macros::datetime!(2026-01-01 00:00 UTC);
    f.clock.set(now);
    let authorizer = f.services.ids.next_admin_id().await.unwrap();
    let target = f.services.ids.next_admin_id().await.unwrap();
    let actor = AdminState::new(authorizer, Eligibility::Active, SecurityEpoch::new(0));
    let mut admin = AdminState::new(target, Eligibility::Invited, SecurityEpoch::new(0));
    admin
        .authorize_enrollment(
            &actor,
            EnrollmentPurpose::Addition,
            admin.epoch(),
            now,
            now + time::Duration::minutes(5),
        )
        .unwrap();
    f.store.seed(|s| {
        s.admins.insert(authorizer, actor);
        s.admins.insert(target, admin);
        s.admin_identities.insert([1; 32], target);
    });
    primary(f, AuthPurpose::Enrollment(EnrollmentPurpose::Addition)).await
}

pub async fn sign_in(f: &Fixture) -> Primary {
    let e = enrollment(f).await;
    let s = &f.services;
    let started = BeginTotpEnrollment {
        uow: &*s.uow,
        admins: &*s.admins,
        sessions: &*s.sessions,
        audit: &*s.audit,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute(BeginTotpEnrollmentInput {
        proof: e.check,
        predecessor: None,
    })
    .await
    .unwrap();
    let reference = s
        .authenticator
        .token_digest(TokenPurpose::Ceremony, started.token)
        .await
        .unwrap();
    let proof = PendingCheck {
        reference,
        binding: started.binding,
        now: f.clock.now().await.unwrap(),
    };
    let done = FinishTotpEnrollment {
        uow: &*s.uow,
        admins: &*s.admins,
        credentials: &*s.credentials,
        sessions: &*s.sessions,
        audit: &*s.audit,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
        ids: &*s.ids,
        policy: &s.policy,
    }
    .execute(FinishTotpEnrollmentInput {
        proof,
        credential: started.credential,
        code: SecretBytes::new(b"654321".to_vec()),
    })
    .await
    .unwrap();
    SignOut {
        uow: &*s.uow,
        admins: &*s.admins,
        sessions: &*s.sessions,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
    }
    .execute(done.token)
    .await
    .unwrap();
    primary(f, AuthPurpose::SignIn).await
}
