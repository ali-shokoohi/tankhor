//! SMS.ir approved-template OTP transport.

use std::{fmt, time::Duration};

use admin::ports::{
    otp_challenge_repository::SubmissionCategory,
    sms_sender::{OtpSms, SmsSender},
};
use identity::ports::{SmsSender as UserSmsSender, SubmissionOutcome, UserOtpSms};
use kernel::error::{DomainError, ErrorCode};
use serde::Serialize;

use crate::{Audience, response_body, user_outcome};

pub struct SmsIrSender {
    audience: Audience,
    client: reqwest::Client,
    base_url: String,
    api_key: reqwest::header::HeaderValue,
    template_id: u64,
    parameter: String,
}

#[derive(Serialize)]
struct Body<'a> {
    mobile: &'a str,
    #[serde(rename = "templateId")]
    template_id: u64,
    parameters: [Parameter<'a>; 1],
}

#[derive(Serialize)]
struct Parameter<'a> {
    name: &'a str,
    value: &'a str,
}

impl SmsIrSender {
    /// # Errors
    /// Rejects invalid endpoint/credentials/template configuration or HTTP client setup.
    pub fn new(
        base_url: &str,
        api_key: &str,
        template_id: u64,
        parameter: &str,
        timeout: Duration,
    ) -> Result<Self, DomainError> {
        let mut key = reqwest::header::HeaderValue::from_str(api_key)
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        key.set_sensitive(true);
        if api_key.is_empty()
            || parameter.is_empty()
            || template_id == 0
            || reqwest::Url::parse(base_url).is_err()
        {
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
            api_key: key,
            template_id,
            parameter: parameter.to_owned(),
        })
    }

    /// Configure this instance with the separately provisioned end-user template.
    ///
    /// # Errors
    /// Rejects missing template/parameter, invalid credentials/endpoint or HTTP client setup.
    pub fn new_user(
        base_url: &str,
        api_key: &str,
        template_id: u64,
        parameter: &str,
        timeout: Duration,
    ) -> Result<Self, DomainError> {
        if api_key.is_empty() || parameter.trim().is_empty() || template_id == 0 {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        let mut key = reqwest::header::HeaderValue::from_str(api_key)
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        key.set_sensitive(true);
        Ok(Self {
            audience: Audience::User,
            client: Audience::user_client(base_url, timeout)?,
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: key,
            template_id,
            parameter: parameter.to_owned(),
        })
    }

    /// Base URL without the sensitive API key, for local test fixture lookup.
    #[must_use]
    pub fn server_url(&self) -> &str {
        &self.base_url
    }
    async fn submit(&self, recipient: &str, code: &str) -> SubmissionCategory {
        let response = self
            .client
            .post(format!("{}/v1/send/verify", self.base_url))
            .header("X-API-KEY", self.api_key.clone())
            .json(&Body {
                mobile: recipient,
                template_id: self.template_id,
                parameters: [Parameter {
                    name: &self.parameter,
                    value: code,
                }],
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
        match value.get("status").and_then(serde_json::Value::as_i64) {
            Some(1) => SubmissionCategory::Accepted,
            Some(_) => SubmissionCategory::Rejected,
            None => SubmissionCategory::Unknown,
        }
    }
}

#[async_trait::async_trait]
impl SmsSender for SmsIrSender {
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
impl UserSmsSender for SmsIrSender {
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

impl fmt::Debug for SmsIrSender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SmsIrSender([REDACTED])")
    }
}
