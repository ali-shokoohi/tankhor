//! Approved-template SMS transports with closed delivery submission categories.

pub mod kavenegar;
pub mod sms_ir;

use admin::ports::otp_challenge_repository::SubmissionCategory;
use identity::ports::SubmissionOutcome;
use kernel::error::{DomainError, ErrorCode};

const MAX_RESPONSE_BYTES: usize = 16 * 1024;

async fn response_body(response: reqwest::Response) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return None;
    }
    let mut response = response;
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                    return None;
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Some(body),
            Err(_) => return None,
        }
    }
}

fn transport_category(error: &reqwest::Error) -> SubmissionCategory {
    if error.is_timeout() {
        SubmissionCategory::Unknown
    } else {
        SubmissionCategory::Unavailable
    }
}

fn http_category(status: reqwest::StatusCode) -> Option<SubmissionCategory> {
    if status.is_success() {
        None
    } else if status == reqwest::StatusCode::REQUEST_TIMEOUT {
        Some(SubmissionCategory::Unknown)
    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        Some(SubmissionCategory::Unavailable)
    } else {
        Some(SubmissionCategory::Rejected)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Audience {
    Console,
    User,
}

impl Audience {
    fn user_client(
        base: &str,
        timeout: std::time::Duration,
    ) -> Result<reqwest::Client, DomainError> {
        let invalid = || DomainError::validation(ErrorCode::InvalidValue);
        let url = reqwest::Url::parse(base).map_err(|_| invalid())?;
        let loopback = url.host_str().is_some_and(|host| {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        });
        if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
            || timeout.is_zero()
        {
            return Err(invalid());
        }
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(timeout)
            .build()
            .map_err(|_| invalid())
    }

    fn transport_category(self, error: &reqwest::Error) -> SubmissionCategory {
        if self == Self::Console {
            transport_category(error)
        } else if error.is_connect() && !error.is_timeout() {
            SubmissionCategory::Unavailable
        } else {
            // No authenticated acknowledgement; a request may have reached the provider.
            SubmissionCategory::Unknown
        }
    }

    fn http_category(self, status: reqwest::StatusCode) -> Option<SubmissionCategory> {
        if self == Self::User && status.is_redirection() {
            return Some(SubmissionCategory::Unknown);
        }
        http_category(status)
    }
}

fn user_outcome(category: SubmissionCategory) -> SubmissionOutcome {
    match category {
        SubmissionCategory::Accepted => SubmissionOutcome::Accepted,
        SubmissionCategory::Rejected => SubmissionOutcome::Rejected,
        SubmissionCategory::Unavailable => SubmissionOutcome::Unavailable,
        SubmissionCategory::Unknown => SubmissionOutcome::Unknown,
    }
}
