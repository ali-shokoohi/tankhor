use admin::{
    domain::{admin_state::EnrollmentPurpose, auth_state::AuthPurpose, secrets::SecretBytes},
    ports::admin_authenticator::{AdminAuthenticator, PasskeyFinish, PasskeyStart},
};
use testkit::fakes::admin_authenticator::FakeAdminAuthenticator;

pub const RP: &str = "console.example.test";
pub const ORIGIN: &str = "https://console.example.test";

pub fn request() -> PasskeyStart {
    let mut context = testkit::contracts::admin_authenticator::context();
    context.binding.purpose = AuthPurpose::Enrollment(EnrollmentPurpose::Addition);
    PasskeyStart {
        context,
        rp_id: RP.into(),
        origin: ORIGIN.into(),
        credentials: vec![],
    }
}

// Pipe public challenge options to the existing local test authenticator. Never
// put its response, cookies, keys or server state in diagnostics.
pub fn signed(operation: &str, options: &SecretBytes, origin: &str) -> SecretBytes {
    let result = std::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../infra-auth/tests/fixtures/webauthn_fixture.py"
        ))
        .args([
            operation,
            std::str::from_utf8(options.expose()).unwrap(),
            origin,
            "1",
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "local test authenticator failed");
    SecretBytes::new(result.stdout)
}

pub async fn registration(auth: &FakeAdminAuthenticator) -> SecretBytes {
    let req = request();
    let challenge = auth.begin_passkey(req.clone()).await.unwrap();
    let finish = PasskeyFinish {
        now: req.context.created_at,
        request: req,
        protected_state: challenge.protected_state,
        response: signed("register", &challenge.public_options, ORIGIN),
    };
    let wrong = PasskeyFinish {
        response: signed(
            "register",
            &challenge.public_options,
            "https://other.example.test",
        ),
        ..finish.clone()
    };
    assert!(auth.finish_passkey(wrong).await.is_err());
    let verified = auth
        .finish_passkey(finish.clone())
        .await
        .expect("valid attestation for the issued registration");
    assert!(auth.finish_passkey(finish).await.is_err());
    assert_eq!(
        verified.credential_id.expose(),
        b"tankhor-local-test-credential-0001"
    );
    verified.credential
}
