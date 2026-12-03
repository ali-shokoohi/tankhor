//! Shared user-purpose crypto and single-submission SMS contracts.

use std::{future::Future, net::IpAddr};

use identity::ports::{
    Bearer, BindingDigest, EncryptedPhone, IdentityCrypto, OperationKey, OriginClaims, OtpBinding,
    OtpCode, PhoneNumber, SignedOrigin, SmsSender, SubmissionOutcome, UserOtpSms,
};
use kernel::ids::{AccountId, UserChallengeId};
use time::Duration;

use super::identity_records::{NOW, id};

/// # Panics
/// Panics if identity crypto violates its contract.
#[expect(
    clippy::too_many_lines,
    reason = "checks cross-purpose separation and redaction in one fixture"
)]
pub async fn identity_crypto_contract(crypto: &impl IdentityCrypto) {
    let first: UserChallengeId = id(1).parse().unwrap();
    let second: UserChallengeId = id(2).parse().unwrap();
    let purpose = OtpBinding::SignIn;
    let other = OtpBinding::PendingRestore(id(3).parse().unwrap());
    let code = OtpCode::parse("012345").unwrap();
    for _ in 0..8 {
        let generated = crypto.issue_otp().await.unwrap();
        assert!(generated.expose().iter().all(u8::is_ascii_digit));
    }
    assert_eq!(code.expose(), b"012345");
    let digest = crypto.digest_otp(first, &purpose, &code).await.unwrap();
    assert_ne!(
        digest,
        crypto.digest_otp(second, &purpose, &code).await.unwrap()
    );
    assert_ne!(
        digest,
        crypto.digest_otp(first, &other, &code).await.unwrap()
    );
    assert!(
        crypto
            .verify_otp(first, &purpose, &code, digest)
            .await
            .unwrap()
    );
    assert!(
        !crypto
            .verify_otp(second, &purpose, &code, digest)
            .await
            .unwrap()
    );
    assert!(
        !crypto
            .verify_otp(first, &other, &code, digest)
            .await
            .unwrap()
    );
    assert!(
        !crypto
            .verify_otp(first, &purpose, &OtpCode::parse("012346").unwrap(), digest)
            .await
            .unwrap()
    );

    let account: AccountId = id(4).parse().unwrap();
    let other_account: AccountId = id(5).parse().unwrap();
    let phone = PhoneNumber::from_canonical("+989000000000").unwrap();
    let lookup = crypto.lookup_digest(&phone).await.unwrap();
    let phone_rate = crypto.phone_rate_key(&phone).await.unwrap();
    let network = crypto
        .network_rate_key(IpAddr::from([192, 0, 2, 9]))
        .await
        .unwrap();
    assert_eq!(lookup, crypto.lookup_digest(&phone).await.unwrap());
    assert_ne!(lookup.as_bytes(), phone_rate.as_bytes());
    assert_ne!(phone_rate.as_bytes(), network.as_bytes());

    let encrypted = crypto.protect_phone(account, &phone).await.unwrap();
    assert!(
        !encrypted
            .expose()
            .windows(phone.expose().len())
            .any(|window| window == phone.expose().as_bytes())
    );
    assert_eq!(crypto.open_phone(account, &encrypted).await.unwrap(), phone);
    let wrong_record = crypto
        .open_phone(other_account, &encrypted)
        .await
        .unwrap_err();
    let mut tampered = encrypted.expose().to_vec();
    tampered[0] ^= 1;
    let tampered_phone = crypto
        .open_phone(account, &EncryptedPhone::from_envelope(tampered))
        .await
        .unwrap_err();

    let claims = OriginClaims {
        origin: OperationKey::new([6; 32]),
        browser: BindingDigest::new([7; 32]),
        expires_at: NOW + Duration::minutes(1),
    };
    let signed = crypto.sign_origin(&claims).await.unwrap();
    browser_crypto_contract(crypto, first).await;
    let flow_phone = crypto
        .seal_flow_phone(claims.browser, &phone)
        .await
        .unwrap();
    assert_eq!(
        crypto
            .open_flow_phone(claims.browser, &flow_phone)
            .await
            .unwrap(),
        phone
    );
    assert!(
        crypto
            .open_flow_phone(BindingDigest::new([8; 32]), &flow_phone)
            .await
            .is_err()
    );
    assert!(crypto.open_phone(account, &flow_phone).await.is_err());
    assert!(
        crypto
            .open_flow_phone(claims.browser, &encrypted)
            .await
            .is_err()
    );
    let mut modified = flow_phone.expose().to_vec();
    modified[0] ^= 1;
    assert!(
        crypto
            .open_flow_phone(claims.browser, &EncryptedPhone::from_envelope(modified))
            .await
            .is_err()
    );
    assert_eq!(crypto.verify_origin(&signed).await.unwrap(), claims);
    let mut tampered = signed.expose().to_vec();
    tampered[0] ^= 1;
    let tampered_origin = crypto
        .verify_origin(&SignedOrigin::from_envelope(tampered))
        .await
        .unwrap_err();

    let bearer = crypto.issue_bearer().await.unwrap();
    let second_bearer = crypto.issue_bearer().await.unwrap();
    assert_ne!(bearer, second_bearer);
    let session = crypto.digest_bearer(&bearer).await.unwrap();
    assert_eq!(session, crypto.digest_bearer(&bearer).await.unwrap());
    assert_ne!(session, crypto.digest_bearer(&second_bearer).await.unwrap());
    assert_ne!(session.as_bytes(), digest.as_bytes());
    let redacted = format!(
        "{phone:?} {code:?} {bearer:?} {encrypted:?} {signed:?} {wrong_record:?} {tampered_phone:?} {tampered_origin:?}"
    );
    assert!(!redacted.contains(phone.expose()));
    assert!(!redacted.contains("012345"));
    assert!(!redacted.contains(&format!("{:?}", bearer.expose())));
    assert!(!redacted.contains(&format!("{:?}", encrypted.expose())));
    assert!(!redacted.contains(&format!("{:?}", signed.expose())));
}

async fn browser_crypto_contract(crypto: &impl IdentityCrypto, challenge: UserChallengeId) {
    let browser = Bearer::from_bytes([1; 32]);
    let tab = Bearer::from_bytes([2; 32]);
    let other_tab = Bearer::from_bytes([3; 32]);
    let binding = crypto.bind_browser_flow(&browser, &tab).await.unwrap();
    assert_ne!(
        binding,
        crypto.bind_browser_flow(&tab, &browser).await.unwrap()
    );
    assert_ne!(
        binding,
        crypto
            .bind_browser_flow(&browser, &other_tab)
            .await
            .unwrap()
    );
    let csrf = crypto.browser_csrf(&browser).await.unwrap();
    assert_ne!(
        &csrf,
        crypto.digest_bearer(&browser).await.unwrap().as_bytes()
    );
    assert_ne!(csrf, crypto.browser_csrf(&tab).await.unwrap());
    let nonce = OperationKey::new([4; 32]);
    let first = crypto
        .verification_key(binding, challenge, nonce, "012345")
        .await
        .unwrap();
    assert_eq!(
        first,
        crypto
            .verification_key(binding, challenge, nonce, "012345")
            .await
            .unwrap()
    );
    assert_ne!(
        first,
        crypto
            .verification_key(binding, challenge, nonce, "012346")
            .await
            .unwrap()
    );
    assert_ne!(
        first,
        crypto
            .verification_key(binding, challenge, OperationKey::new([5; 32]), "012345")
            .await
            .unwrap()
    );
}

/// The observer runs the same assertion for each isolated outcome while the
/// fixture owns transport capture and script selection.
///
/// # Panics
/// Panics if the submission or its captured representation violates the contract.
pub async fn identity_sms_sender_contract<F: Future<Output = Vec<UserOtpSms>>>(
    sender: &impl SmsSender,
    expected: SubmissionOutcome,
    captured: impl FnOnce() -> F,
) {
    let message = UserOtpSms {
        challenge: id(8).parse().unwrap(),
        recipient: PhoneNumber::from_canonical("+989000000001").unwrap(),
        code: OtpCode::parse("009876").unwrap(),
        expires_at: NOW + Duration::minutes(2),
    };
    let outcome = sender.send_otp(message.clone()).await;
    assert_eq!(outcome, expected);
    assert_eq!(
        captured().await,
        vec![message.clone()],
        "one submission with intact recipient and digits"
    );
    let diagnostic = format!("{outcome:?} {message:?}");
    assert!(!diagnostic.contains(message.recipient.expose()));
    assert!(!diagnostic.contains("009876"));
}
