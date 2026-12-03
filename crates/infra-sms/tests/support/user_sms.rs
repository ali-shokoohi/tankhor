use std::time::Duration;

use identity::ports::{OtpCode, PhoneNumber, SmsSender, SubmissionOutcome, UserOtpSms};
use time::OffsetDateTime;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

pub const TIMEOUT: Duration = Duration::from_millis(100);

pub fn captured(phone: &str, code: &str) -> UserOtpSms {
    UserOtpSms {
        challenge: "019a53a0-0000-7000-8000-000000000008".parse().unwrap(),
        recipient: PhoneNumber::from_canonical(phone).unwrap(),
        code: OtpCode::parse(code).unwrap(),
        // Only the recipient and code travel on the provider wire.
        expires_at: OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(2),
    }
}

pub fn assert_redacted(sender: &impl std::fmt::Debug, key: &str) {
    let diagnostics = format!("{sender:?}");
    assert!(!diagnostics.contains(key));
    assert!(!diagnostics.contains(&format!("{:?}", key.as_bytes())));
    assert!(!diagnostics.contains("009876"));
    assert!(!diagnostics.contains("+989000000001"));
}

pub async fn refuses_redirect_and_bounds_timeout<T: SmsSender>(sender: impl Fn(&str) -> T) {
    let destination = MockServer::start().await;
    let redirect = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(307).insert_header("location", destination.uri()))
        .mount(&redirect)
        .await;
    let message = captured("+989000000001", "009876");
    assert_eq!(
        sender(&redirect.uri()).send_otp(message.clone()).await,
        SubmissionOutcome::Unknown,
    );
    assert_eq!(redirect.received_requests().await.unwrap().len(), 1);
    assert!(destination.received_requests().await.unwrap().is_empty());

    let slow = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(3)))
        .mount(&slow)
        .await;
    let client = sender(&slow.uri());
    let outcome = tokio::time::timeout(Duration::from_secs(1), client.send_otp(message))
        .await
        .expect("transport must enforce its configured deadline");
    assert_eq!(outcome, SubmissionOutcome::Unknown);
    assert_eq!(slow.received_requests().await.unwrap().len(), 1);
}
