//! Kavenegar approved-template OTP transport.

use std::{fmt, time::Duration};

use admin::{
    domain::secrets::SecretBytes,
    ports::{
        otp_challenge_repository::SubmissionCategory,
        sms_sender::{OtpSms, SmsSender},
    },
};
use identity::ports::{SmsSender as UserSmsSender, SubmissionOutcome, UserOtpSms};
use kernel::error::{DomainError, ErrorCode};
use serde::Serialize;

use crate::{Audience, response_body, user_outcome};

pub struct KavenegarSender {
    audience: Audience,
    client: reqwest::Client,
    base_url: String,
    api_key: SecretBytes,
    template: String,
}

#[derive(Serialize)]
struct Form<'a> {
    receptor: &'a str,
    token: &'a str,
    template: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl KavenegarSender {
    /// # Errors
    /// Rejects an invalid endpoint, empty credentials/template or HTTP client configuration.
    pub fn new(
        base_url: &str,
        api_key: &str,
        template: &str,
        timeout: Duration,
    ) -> Result<Self, DomainError> {
        if api_key.is_empty() || template.is_empty() || reqwest::Url::parse(base_url).is_err() {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout)
            .build()
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        Ok(Self {
            audience: Audience::Console,
            client,
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: SecretBytes::new(api_key.as_bytes().to_vec()),
            template: template.to_owned(),
        })
    }

    /// Configure this instance with the separately provisioned end-user template.
    ///
    /// # Errors
    /// Rejects missing template, invalid credentials/endpoint or HTTP client setup.
    pub fn new_user(
        base_url: &str,
        api_key: &str,
        template: &str,
        timeout: Duration,
    ) -> Result<Self, DomainError> {
        if api_key.is_empty() || template.trim().is_empty() || matches!(api_key, "." | "..") {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        Ok(Self {
            audience: Audience::User,
            client: Audience::user_client(base_url, timeout)?,
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: SecretBytes::new(api_key.as_bytes().to_vec()),
            template: template.to_owned(),
        })
    }

    /// Base URL without the sensitive key path, for local test fixture lookup.
    #[must_use]
    pub fn server_url(&self) -> &str {
        &self.base_url
    }
    async fn submit(&self, recipient: &str, code: &str) -> SubmissionCategory {
        let Ok(api_key) = std::str::from_utf8(self.api_key.expose()) else {
            return SubmissionCategory::Rejected;
        };
        let request = if self.audience == Audience::Console {
            self.client
                .post(format!("{}/v1/{api_key}/verify/lookup.json", self.base_url))
        } else {
            let Ok(mut url) = reqwest::Url::parse(&self.base_url) else {
                return SubmissionCategory::Rejected;
            };
            let Ok(mut path) = url.path_segments_mut() else {
                return SubmissionCategory::Rejected;
            };
            path.pop_if_empty()
                .extend(["v1", api_key, "verify", "lookup.json"]);
            drop(path);
            self.client.post(url)
        };
        let response = request
            .form(&Form {
                receptor: recipient,
                token: code,
                template: &self.template,
                kind: "sms",
            })
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => return self.audience.transport_category(&error),
        };
        if let Some(category) = self.audience.http_category(response.status()) {
            return category;
        }
        let Some(body) = response_body(response).await else {
            return SubmissionCategory::Unknown;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) else {
            return SubmissionCategory::Unknown;
        };
        match value
            .pointer("/return/status")
            .and_then(serde_json::Value::as_i64)
        {
            Some(200) => SubmissionCategory::Accepted,
            Some(_) => SubmissionCategory::Rejected,
            None => SubmissionCategory::Unknown,
        }
    }
}

#[async_trait::async_trait]
impl SmsSender for KavenegarSender {
    async fn send_otp(&self, request: OtpSms) -> SubmissionCategory {
        if self.audience != Audience::Console {
            return SubmissionCategory::Rejected;
        }
        let (Ok(recipient), Ok(code)) = (
            std::str::from_utf8(request.recipient.expose()),
            std::str::from_utf8(request.code.expose()),
        ) else {
            return SubmissionCategory::Rejected;
        };
        self.submit(recipient, code).await
    }
}

#[async_trait::async_trait]
impl UserSmsSender for KavenegarSender {
    async fn send_otp(&self, request: UserOtpSms) -> SubmissionOutcome {
        if self.audience != Audience::User {
            return SubmissionOutcome::Rejected;
        }
        let Ok(code) = std::str::from_utf8(request.code.expose()) else {
            return SubmissionOutcome::Rejected;
        };
        user_outcome(self.submit(request.recipient.expose(), code).await)
    }
}

impl fmt::Debug for KavenegarSender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("KavenegarSender([REDACTED])")
    }
}
