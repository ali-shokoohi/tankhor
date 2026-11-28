use admin::{
    domain::secrets::SecretBytes,
    ports::admin_authenticator::{PasskeyChallenge, PasskeyStart, VerifiedPasskey},
};
use testkit::{
    contracts::admin_authenticator::{
        AdminAuthenticatorContractHarness, admin_authenticator_contract,
    },
    fakes::admin_authenticator::FakeAdminAuthenticator,
};
use time::OffsetDateTime;

struct Harness(FakeAdminAuthenticator);
#[tokio::test]
async fn browser_assertion_verifies_signature_binding_expiry_and_single_use() {
    use admin::{
        domain::auth_state::AuthPurpose,
        ports::admin_authenticator::{AdminAuthenticator, PasskeyFinish},
    };
    use browser_passkey::{ORIGIN, RP, registration, request, signed};
    let auth = FakeAdminAuthenticator::browser_fixture(RP, ORIGIN).unwrap();
    let mut req = request();
    req.context.binding.purpose = AuthPurpose::SignIn;
    req.credentials = vec![registration(&auth).await];
    let challenge = auth
        .begin_passkey(req.clone())
        .await
        .expect("registered credential must start an assertion");
    let valid = PasskeyFinish {
        response: signed("authenticate", &challenge.public_options, ORIGIN),
        protected_state: challenge.protected_state,
        now: req.context.created_at,
        request: req.clone(),
    };
    let mut bad: serde_json::Value = serde_json::from_slice(valid.response.expose()).unwrap();
    bad["response"]["signature"] = "AAAA".into();
    let mut other = req;
    other.context.challenge = "019a53a0-0000-7000-8000-000000000007".parse().unwrap();
    let other = auth.begin_passkey(other).await.unwrap();
    for invalid in [
        PasskeyFinish {
            response: SecretBytes::new(serde_json::to_vec(&bad).unwrap()),
            ..valid.clone()
        },
        PasskeyFinish {
            response: signed(
                "authenticate",
                &challenge.public_options,
                "https://other.example.test",
            ),
            ..valid.clone()
        },
        PasskeyFinish {
            response: signed("authenticate", &other.public_options, ORIGIN),
            ..valid.clone()
        },
        PasskeyFinish {
            now: valid.request.context.expires_at,
            ..valid.clone()
        },
    ] {
        assert!(auth.finish_passkey(invalid).await.is_err());
    }
    assert!(auth.finish_passkey(valid.clone()).await.is_ok());
    assert!(auth.finish_passkey(valid).await.is_err());
}
#[path = "support/browser_passkey.rs"]
mod browser_passkey;

#[tokio::test]
async fn browser_registration_verifies_origin_and_consumes_state_once() {
    let auth =
        FakeAdminAuthenticator::browser_fixture(browser_passkey::RP, browser_passkey::ORIGIN)
            .unwrap();
    let credential = browser_passkey::registration(&auth).await;
    assert!(!credential.expose().is_empty());
}
impl AdminAuthenticatorContractHarness for Harness {
    type Authenticator = FakeAdminAuthenticator;
    fn authenticator(&self) -> &Self::Authenticator {
        &self.0
    }
    fn passkey_response(
        &self,
        request: &PasskeyStart,
        challenge: &PasskeyChallenge,
    ) -> SecretBytes {
        self.0.passkey_fixture(request, challenge).unwrap()
    }
    fn passkey_credentials(&self) -> Vec<SecretBytes> {
        self.0.passkey_credentials()
    }
    fn verified_passkey(&self) -> VerifiedPasskey {
        self.0.verified_passkey()
    }
    fn totp_proof(&self, envelope: &SecretBytes, now: OffsetDateTime) -> (SecretBytes, u64) {
        self.0.totp_fixture(envelope, now).unwrap()
    }
}
#[tokio::test]
async fn admin_authenticator_fake_passes_contract() {
    admin_authenticator_contract(&Harness(FakeAdminAuthenticator::controlled_fixture())).await;
}

#[tokio::test]
async fn enrollment_returns_browser_creation_options_for_the_configured_rp() {
    use admin::{
        domain::{admin_state::EnrollmentPurpose, auth_state::AuthPurpose},
        ports::admin_authenticator::AdminAuthenticator,
    };
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let auth = FakeAdminAuthenticator::browser_fixture(
        "console.example.test",
        "https://console.example.test",
    )
    .unwrap();
    let mut context = testkit::contracts::admin_authenticator::context();
    context.binding.purpose = AuthPurpose::Enrollment(EnrollmentPurpose::Addition);
    let issued = auth
        .begin_passkey(PasskeyStart {
            context,
            rp_id: "console.example.test".into(),
            origin: "https://console.example.test".into(),
            credentials: vec![],
        })
        .await
        .unwrap();
    // Parse only public browser options; no new Rust dependency for this diagnostic.
    let mut parser = Command::new("python3")
        .args(["-I", "-c", "import json,sys; p=json.load(sys.stdin)['publicKey']; assert p['rp']['id']=='console.example.test' and p['challenge'] and p['user']['id'] and p['pubKeyCredParams']"])
        .stdin(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    parser
        .stdin
        .take()
        .unwrap()
        .write_all(issued.public_options.expose())
        .unwrap();
    assert!(
        parser.wait().unwrap().success(),
        "fake registration must issue WebAuthn creation-options JSON for its configured RP"
    );
}

#[tokio::test]
async fn queued_recipient_fake_passes_contract() {
    testkit::contracts::admin_authenticator::intake_recipient_contract(&Harness(
        FakeAdminAuthenticator::controlled_fixture(),
    ))
    .await;
}

#[tokio::test]
async fn network_origin_fake_passes_contract() {
    testkit::contracts::admin_authenticator::network_origin_contract(&Harness(
        FakeAdminAuthenticator::controlled_fixture(),
    ))
    .await;
}

#[tokio::test]
async fn fixture_enrollment_and_sign_in_use_distinct_totp_steps() {
    use admin::{
        domain::auth_state::AuthStage,
        ports::admin_authenticator::{AdminAuthenticator, TotpCheck},
    };
    let auth = FakeAdminAuthenticator::controlled_fixture();
    let mut ctx = testkit::contracts::admin_authenticator::context();
    ctx.binding.stage = AuthStage::Totp;
    let first = ctx.created_at;
    let second = first + time::Duration::seconds(30);
    let issued = auth.begin_totp(ctx.clone()).await.unwrap();
    let check = |now, code: &[u8]| TotpCheck {
        context: ctx.clone(),
        envelope: issued.envelope.clone(),
        code: SecretBytes::new(code.to_vec()),
        now,
    };
    let start = auth.verify_totp(check(first, b"654321")).await.unwrap();
    let next = auth
        .verify_totp(check(second, b"654322"))
        .await
        .expect("the controlled sign-in vector must verify one step after enrollment");
    assert_eq!(next, start + 1);
    assert!(auth.verify_totp(check(second, b"654321")).await.is_err());
    assert!(auth.verify_totp(check(first, b"654322")).await.is_err());
    assert!(
        auth.verify_totp(check(second + time::Duration::SECOND, b"654322"))
            .await
            .is_err()
    );
}
