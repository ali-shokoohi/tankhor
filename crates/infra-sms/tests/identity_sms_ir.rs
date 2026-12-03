#[path = "support/user_sms.rs"]
mod user_sms;

use identity::ports::SubmissionOutcome;
use infra_sms::sms_ir::SmsIrSender;
use testkit::contracts::identity_secrets::identity_sms_sender_contract;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};

const KEY: &str = "synthetic-sms-ir-user-key";
const TEMPLATE: u64 = 789_123;
const PARAMETER: &str = "USER_CODE";

fn sender(url: &str) -> SmsIrSender {
    SmsIrSender::new_user(url, KEY, TEMPLATE, PARAMETER, user_sms::TIMEOUT).unwrap()
}

#[tokio::test]
async fn identity_sms_sender_contract_sms_ir() {
    use SubmissionOutcome::{Accepted, Rejected, Unavailable, Unknown};
    for (expected, response) in [
        (
            Accepted,
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"status":1})),
        ),
        (
            Rejected,
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"status":0})),
        ),
        (Unavailable, ResponseTemplate::new(503)),
        (
            Unknown,
            ResponseTemplate::new(200).set_body_string("malformed"),
        ),
        (
            Unknown,
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"status":"1"})),
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/send/verify"))
            .and(header("x-api-key", KEY))
            .respond_with(response)
            .mount(&server)
            .await;
        let adapter = sender(&server.uri());
        identity_sms_sender_contract(&adapter, expected, || async {
            let requests = server.received_requests().await.unwrap();
            assert_eq!(requests.len(), 1);
            let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
            assert_eq!(body.as_object().unwrap().len(), 3);
            assert_eq!(body["templateId"], TEMPLATE);
            let parameters = body["parameters"].as_array().unwrap();
            assert_eq!(parameters.len(), 1);
            assert_eq!(parameters[0]["name"], PARAMETER);
            vec![user_sms::captured(
                body["mobile"].as_str().unwrap(),
                parameters[0]["value"].as_str().unwrap(),
            )]
        })
        .await;
        user_sms::assert_redacted(&adapter, KEY);
    }
}

#[tokio::test]
async fn user_sms_ir_refuses_redirect_and_bounds_timeout() {
    user_sms::refuses_redirect_and_bounds_timeout(sender).await;
}
