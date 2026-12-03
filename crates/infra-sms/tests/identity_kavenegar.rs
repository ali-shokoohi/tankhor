#[path = "support/user_sms.rs"]
mod user_sms;

use identity::ports::SubmissionOutcome;
use infra_sms::kavenegar::KavenegarSender;
use testkit::contracts::identity_secrets::identity_sms_sender_contract;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const KEY: &str = "synthetic-kavenegar-user-key";
const TEMPLATE: &str = "synthetic-kavenegar-user-template";

fn sender(url: &str) -> KavenegarSender {
    KavenegarSender::new_user(url, KEY, TEMPLATE, user_sms::TIMEOUT).unwrap()
}

#[tokio::test]
async fn identity_sms_sender_contract_kavenegar() {
    use SubmissionOutcome::{Accepted, Rejected, Unavailable, Unknown};
    for (expected, response) in [
        (
            Accepted,
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"return":{"status":200}})),
        ),
        (
            Rejected,
            ResponseTemplate::new(400).set_body_json(serde_json::json!({"return":{"status":400}})),
        ),
        (Unavailable, ResponseTemplate::new(503)),
        (
            Unknown,
            ResponseTemplate::new(200).set_body_string("malformed"),
        ),
        (
            Unknown,
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"return":{"status":"200"}})),
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(format!("/v1/{KEY}/verify/lookup.json")))
            .respond_with(response)
            .mount(&server)
            .await;
        let adapter = sender(&server.uri());
        identity_sms_sender_contract(&adapter, expected, || async {
            let requests = server.received_requests().await.unwrap();
            assert_eq!(requests.len(), 1);
            let body = std::str::from_utf8(&requests[0].body).unwrap();
            let fields: std::collections::BTreeMap<_, _> = body
                .split('&')
                .map(|field| field.split_once('=').unwrap())
                .collect();
            assert_eq!(body.split('&').count(), 4);
            assert_eq!(fields.get("template"), Some(&TEMPLATE));
            assert_eq!(fields.get("type"), Some(&"sms"));
            let phone = fields["receptor"].replacen("%2B", "+", 1);
            vec![user_sms::captured(&phone, fields["token"])]
        })
        .await;
        user_sms::assert_redacted(&adapter, KEY);
    }
}

#[tokio::test]
async fn user_kavenegar_refuses_redirect_and_bounds_timeout() {
    user_sms::refuses_redirect_and_bounds_timeout(sender).await;
}
