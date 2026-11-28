#![allow(dead_code)]

use admin::{
    domain::{
        audit::AuditAction,
        auth_state::BindingDigest,
        otp_state::OtpDigest,
        secrets::SecretBytes,
        security_policy::{RateLimitInput, SecurityPolicy, SecurityPolicyInput},
    },
    ports::{
        admin_authenticator::{
            AdminAuthenticator, CeremonyContext, IssuedOtp, PasskeyChallenge, PasskeyFinish,
            PasskeyStart, ProtectionContext, TokenPurpose, TotpCheck, TotpEnrollment,
            VerifiedPasskey,
        },
        admin_repository::IdentityDigest,
        audit_repository::{AuditFilter, AuditQuery, AuditRepository},
    },
};
use infra_auth::admin_authenticator::RealAdminAuthenticator;
use infra_postgres::{
    admin_credential_repository::PostgresAdminCredentialRepository,
    admin_repository::PostgresAdminRepository, audit_repository::PostgresAuditRepository,
    otp_challenge_repository::PostgresOtpChallengeRepository,
    rate_limit_repository::PostgresRateLimitRepository, session_store::PostgresSessionStore,
    unit_of_work::PostgresUnitOfWork,
};
use infra_sms::{kavenegar::KavenegarSender, sms_ir::SmsIrSender};
use kernel::{
    ids::ChallengeId,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use std::{process::Command, time::Duration as StdDuration};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};
use time::OffsetDateTime;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

pub(super) const KEY_ID: &str = "real-access-contract";
const API_KEY: &str = "local-wiremock-key";

pub fn now() -> OffsetDateTime {
    time::macros::datetime!(2026-01-01 00:00 UTC)
}

pub fn secret(value: &str) -> SecretBytes {
    SecretBytes::new(value.as_bytes().to_vec())
}

pub fn policy() -> SecurityPolicy {
    SecurityPolicy::try_from(SecurityPolicyInput {
        otp_ttl_seconds: Some(60),
        primary_proof_ttl_seconds: Some(60),
        ceremony_ttl_seconds: Some(60),
        enrollment_ttl_seconds: Some(300),
        session_idle_ttl_seconds: Some(60),
        session_absolute_ttl_seconds: Some(300),
        otp_max_attempts: Some(3),
        otp_intake_capacity: Some(16),
        subject_rate_limit: Some(RateLimitInput {
            max_attempts: Some(20),
            window_seconds: Some(300),
        }),
        origin_rate_limit: Some(RateLimitInput {
            max_attempts: Some(20),
            window_seconds: Some(300),
        }),
        rp_id: Some("console.example.test".into()),
        origin: Some("https://console.example.test".into()),
    })
    .unwrap()
}

pub struct RealAccess {
    pub database: FixtureDatabase,
    pub uow: PostgresUnitOfWork,
    pub admins: PostgresAdminRepository,
    pub credentials: PostgresAdminCredentialRepository,
    pub sessions: PostgresSessionStore,
    pub otps: PostgresOtpChallengeRepository,
    pub rates: PostgresRateLimitRepository,
    pub audit: PostgresAuditRepository,
    pub authenticator: RealAdminAuthenticator,
    pub clock: FixedClock,
    pub ids: SequenceIdGenerator,
    pub policy: SecurityPolicy,
}

impl RealAccess {
    pub async fn connect(database: FixtureDatabase) -> Self {
        let pool = database
            .connect_runtime_pool(12)
            .await
            .expect("connect restricted real-access pool");
        let uow = PostgresUnitOfWork::new(pool);
        Self {
            database,
            admins: PostgresAdminRepository::new(uow.clone()),
            credentials: PostgresAdminCredentialRepository::new(uow.clone()),
            sessions: PostgresSessionStore::new(uow.clone()),
            otps: PostgresOtpChallengeRepository::new(uow.clone()),
            rates: PostgresRateLimitRepository::new(uow.clone()),
            audit: PostgresAuditRepository::new(uow.clone()),
            authenticator: RealAdminAuthenticator::new(
                [41; 32],
                KEY_ID,
                "console.example.test",
                "https://console.example.test",
            )
            .unwrap(),
            clock: FixedClock::new(now()),
            ids: SequenceIdGenerator::new(1_000),
            policy: policy(),
            uow,
        }
    }

    pub async fn audit_entries(
        &self,
        action: AuditAction,
    ) -> Vec<admin::domain::audit::AuditReadEntry> {
        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let page = self
            .audit
            .search(
                &mut tx,
                AuditQuery::new(
                    AuditFilter::new(None, Some(action), None, None, None).unwrap(),
                    None,
                    100,
                )
                .unwrap(),
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        assert!(page.next.is_none());
        page.entries
    }

    pub async fn close(self) {
        self.uow.pool().close().await;
        self.database.close().await;
    }
}

pub struct CoordinatedAuthenticator<'a> {
    inner: &'a RealAdminAuthenticator,
    passkey_start: Option<&'a std::sync::OnceLock<CeremonyContext>>,
    passkey_barrier: Option<&'a tokio::sync::Barrier>,
    otp_barrier: Option<&'a tokio::sync::Barrier>,
    totp_barrier: Option<&'a tokio::sync::Barrier>,
    totp_ready: Option<&'a tokio::sync::Notify>,
    totp_resume: Option<&'a tokio::sync::Notify>,
}

impl<'a> CoordinatedAuthenticator<'a> {
    pub fn observe_passkey_start(
        inner: &'a RealAdminAuthenticator,
        start: &'a std::sync::OnceLock<CeremonyContext>,
    ) -> Self {
        Self {
            inner,
            passkey_start: Some(start),
            passkey_barrier: None,
            otp_barrier: None,
            totp_barrier: None,
            totp_ready: None,
            totp_resume: None,
        }
    }

    pub fn passkey_race(
        inner: &'a RealAdminAuthenticator,
        barrier: &'a tokio::sync::Barrier,
    ) -> Self {
        Self {
            inner,
            passkey_barrier: Some(barrier),
            passkey_start: None,
            otp_barrier: None,
            totp_barrier: None,
            totp_ready: None,
            totp_resume: None,
        }
    }

    pub fn otp_race(inner: &'a RealAdminAuthenticator, barrier: &'a tokio::sync::Barrier) -> Self {
        Self {
            inner,
            passkey_barrier: None,
            otp_barrier: Some(barrier),
            passkey_start: None,
            totp_barrier: None,
            totp_ready: None,
            totp_resume: None,
        }
    }

    pub fn totp_race(inner: &'a RealAdminAuthenticator, barrier: &'a tokio::sync::Barrier) -> Self {
        Self {
            inner,
            passkey_barrier: None,
            otp_barrier: None,
            totp_barrier: Some(barrier),
            passkey_start: None,
            totp_ready: None,
            totp_resume: None,
        }
    }

    pub fn paused_totp(
        inner: &'a RealAdminAuthenticator,
        ready: &'a tokio::sync::Notify,
        resume: &'a tokio::sync::Notify,
    ) -> Self {
        Self {
            inner,
            passkey_barrier: None,
            otp_barrier: None,
            totp_barrier: None,
            totp_ready: Some(ready),
            passkey_start: None,
            totp_resume: Some(resume),
        }
    }
}

#[async_trait::async_trait]
impl AdminAuthenticator for CoordinatedAuthenticator<'_> {
    async fn network_origin_digest(
        &self,
        peer: std::net::IpAddr,
    ) -> Result<BindingDigest, kernel::error::DomainError> {
        self.inner.network_origin_digest(peer).await
    }

    async fn identity_digest(
        &self,
        phone: SecretBytes,
    ) -> Result<IdentityDigest, kernel::error::DomainError> {
        self.inner.identity_digest(phone).await
    }

    async fn issue_otp(
        &self,
        challenge: ChallengeId,
    ) -> Result<IssuedOtp, kernel::error::DomainError> {
        self.inner.issue_otp(challenge).await
    }

    async fn verify_otp(
        &self,
        challenge: ChallengeId,
        code: SecretBytes,
        digest: OtpDigest,
    ) -> Result<bool, kernel::error::DomainError> {
        let valid = self.inner.verify_otp(challenge, code, digest).await?;
        if let Some(barrier) = self.otp_barrier {
            barrier.wait().await;
        }
        Ok(valid)
    }

    async fn issue_token(
        &self,
        purpose: TokenPurpose,
    ) -> Result<SecretBytes, kernel::error::DomainError> {
        self.inner.issue_token(purpose).await
    }

    async fn token_digest(
        &self,
        purpose: TokenPurpose,
        token: SecretBytes,
    ) -> Result<BindingDigest, kernel::error::DomainError> {
        self.inner.token_digest(purpose, token).await
    }

    async fn protect(
        &self,
        context: ProtectionContext,
        plaintext: SecretBytes,
    ) -> Result<SecretBytes, kernel::error::DomainError> {
        self.inner.protect(context, plaintext).await
    }

    async fn unprotect(
        &self,
        context: ProtectionContext,
        envelope: SecretBytes,
    ) -> Result<SecretBytes, kernel::error::DomainError> {
        self.inner.unprotect(context, envelope).await
    }

    async fn begin_passkey(
        &self,
        request: PasskeyStart,
    ) -> Result<PasskeyChallenge, kernel::error::DomainError> {
        if let Some(start) = self.passkey_start {
            assert!(start.set(request.context.clone()).is_ok());
        }
        self.inner.begin_passkey(request).await
    }

    async fn finish_passkey(
        &self,
        request: PasskeyFinish,
    ) -> Result<VerifiedPasskey, kernel::error::DomainError> {
        let verified = self.inner.finish_passkey(request).await?;
        if let Some(barrier) = self.passkey_barrier {
            barrier.wait().await;
        }
        Ok(verified)
    }

    async fn begin_totp(
        &self,
        context: CeremonyContext,
    ) -> Result<TotpEnrollment, kernel::error::DomainError> {
        self.inner.begin_totp(context).await
    }

    async fn verify_totp(&self, request: TotpCheck) -> Result<u64, kernel::error::DomainError> {
        let step = self.inner.verify_totp(request).await?;
        if let Some(barrier) = self.totp_barrier {
            barrier.wait().await;
        }
        if let Some(ready) = self.totp_ready {
            ready.notify_one();
            self.totp_resume.unwrap().notified().await;
        }
        Ok(step)
    }
}

pub struct SmsFixture {
    pub server: MockServer,
    pub primary: KavenegarSender,
    pub secondary: SmsIrSender,
}

impl SmsFixture {
    pub async fn start() -> Self {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(format!("/v1/{API_KEY}/verify/lookup.json")))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"return":{"status":200}}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/send/verify"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"status":1}"#))
            .mount(&server)
            .await;
        let primary = KavenegarSender::new(
            &server.uri(),
            API_KEY,
            "admin-otp",
            StdDuration::from_secs(2),
        )
        .unwrap();
        let secondary = SmsIrSender::new(
            &server.uri(),
            API_KEY,
            42,
            "code",
            StdDuration::from_secs(2),
        )
        .unwrap();
        Self {
            server,
            primary,
            secondary,
        }
    }
}

pub fn passkey_response(operation: &str, options: &SecretBytes, counter: u64) -> SecretBytes {
    let output = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../infra-auth/tests/fixtures/webauthn_fixture.py"
        ))
        .arg(operation)
        .arg(String::from_utf8(options.expose().to_vec()).unwrap())
        .arg("https://console.example.test")
        .arg(counter.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "local signed passkey fixture failed"
    );
    SecretBytes::new(output.stdout)
}
