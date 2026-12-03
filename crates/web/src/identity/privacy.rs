//! Protected privacy page. The served app has no authoritative balance source.

use std::sync::Arc;

use askama::Template;
use axum::{
    Extension, Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
};
use identity::ports::{Bearer, Tokens};
use kernel::{error::DomainError, locale::Locale};
use serde::Deserialize;
use time::OffsetDateTime;

use super::signin::{
    FLOW, IdentityWeb, SESSION, SIGN_IN, bearer_cookie, is_hx, language, navigate, unavailable,
};

pub struct PrivacyReview {
    pub reference: String,
    pub amount: Tokens,
    pub deadline: OffsetDateTime,
}

pub enum PrivacyReviewProvider {
    Denied,
    Unavailable,
    Reviewed(PrivacyReview),
    ReviewAgain(PrivacyReview),
    Pending { deadline: OffsetDateTime },
}

/// Server-owned review handling for isolated route fixtures. The served app
/// installs no provider until an authoritative balance source is available.
#[async_trait::async_trait]
pub trait PrivacyDisclosure: Send + Sync {
    async fn review(&self, bearer: &Bearer) -> Result<PrivacyReviewProvider, DomainError>;
    async fn confirm(
        &self,
        bearer: &Bearer,
        reference: &str,
    ) -> Result<PrivacyReviewProvider, DomainError>;
}

pub(super) async fn review(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    provider: Option<Extension<Arc<dyn PrivacyDisclosure>>>,
) -> Response {
    display(&web, &headers, provider, None).await
}

#[derive(Deserialize)]
pub(super) struct Decision {
    intent: Intent,
    reference: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Intent {
    Confirm,
    Cancel,
}

pub(super) async fn confirm(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    provider: Option<Extension<Arc<dyn PrivacyDisclosure>>>,
    Form(decision): Form<Decision>,
) -> Response {
    display(&web, &headers, provider, Some(decision)).await
}

async fn display(
    web: &IdentityWeb,
    headers: &HeaderMap,
    provider: Option<Extension<Arc<dyn PrivacyDisclosure>>>,
    decision: Option<Decision>,
) -> Response {
    let hx = is_hx(headers);
    let (Some(bearer), Some(flow)) = (
        bearer_cookie(headers, SESSION),
        bearer_cookie(headers, FLOW),
    ) else {
        return navigate(SIGN_IN, hx);
    };
    let (locale, theme) = match web.services.access().execute(Some(&bearer)).await {
        Ok(Some(view)) => (view.preferences.locale, view.preferences.theme),
        Ok(None) => return navigate(SIGN_IN, hx),
        Err(_) => return unavailable(),
    };
    if matches!(
        &decision,
        Some(Decision {
            intent: Intent::Cancel,
            ..
        })
    ) {
        return navigate("/account", hx);
    }
    let result = match (provider, decision) {
        (None, _) => Ok(PrivacyReviewProvider::Unavailable),
        (Some(Extension(provider)), None) => provider.review(&bearer).await,
        (
            Some(Extension(provider)),
            Some(Decision {
                reference: Some(reference),
                ..
            }),
        ) => provider.confirm(&bearer, &reference).await,
        _ => Ok(PrivacyReviewProvider::Denied),
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let (status, terms, deadline, message_key) = match result {
        Ok(PrivacyReviewProvider::Reviewed(terms)) => (StatusCode::OK, Some(terms), None, None),
        Ok(PrivacyReviewProvider::ReviewAgain(terms)) => (
            StatusCode::CONFLICT,
            Some(terms),
            None,
            Some("identity-privacy-changed"),
        ),
        Ok(PrivacyReviewProvider::Pending { deadline }) => (
            StatusCode::OK,
            None,
            Some(deadline),
            Some("identity-privacy-pending"),
        ),
        Ok(PrivacyReviewProvider::Denied) => return StatusCode::FORBIDDEN.into_response(),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            None,
            None,
            Some("identity-privacy-unavailable"),
        ),
    };
    let label = |key: &str| web.catalog.format(locale, key, &[]);
    let page = Page::new(label, locale, theme, csrf, terms, deadline, message_key);
    let Ok(page) = page else { return unavailable() };
    let body = if hx {
        Fragment { page: &page }.render()
    } else {
        page.render()
    };
    body.map_or_else(
        |_| unavailable(),
        |body| (status, [("X-Tankhor-Identity-Panel", "1")], Html(body)).into_response(),
    )
}

#[derive(Template)]
#[template(path = "identity/privacy.html")]
struct Page {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    title: String,
    forfeiture: String,
    balance: String,
    recovery_until: String,
    retry: String,
    confirm: String,
    cancel: String,
    message: Option<String>,
    terms: Option<RenderedReview>,
    deadline: Option<String>,
    csrf: String,
}

struct RenderedReview {
    reference: String,
    amount: String,
    deadline: String,
}

impl Page {
    fn new<E>(
        label: impl Fn(&str) -> Result<String, E>,
        locale: Locale,
        theme: kernel::locale::Theme,
        csrf: String,
        terms: Option<PrivacyReview>,
        deadline: Option<OffsetDateTime>,
        message: Option<&str>,
    ) -> Result<Self, E> {
        let (lang, dir) = language(locale);
        Ok(Self {
            lang,
            dir,
            theme: theme.as_str(),
            csrf,
            title: label("identity-privacy-title")?,
            forfeiture: label("identity-privacy-forfeiture")?,
            balance: label("identity-privacy-balance")?,
            recovery_until: label("identity-privacy-deadline")?,
            retry: label("identity-privacy-retry")?,
            confirm: label("identity-privacy-confirm")?,
            cancel: label("identity-cancel")?,
            message: message.map(&label).transpose()?,
            deadline: deadline.map(|value| value.date().to_string()),
            terms: terms.map(|t| RenderedReview {
                reference: t.reference,
                amount: t.amount.0.to_string(),
                deadline: t.deadline.date().to_string(),
            }),
        })
    }
}

#[derive(Template)]
#[template(path = "identity/privacy_fragment.html")]
struct Fragment<'a> {
    page: &'a Page,
}
