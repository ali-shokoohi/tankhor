//! Protected end-user account entry and shared personal-surface guard.

use askama::Template;
use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use identity::application::{access::AccountView, signout::SignOut};
use kernel::error::DomainError;

use super::signin::{
    FLOW, IdentityWeb, SESSION, SIGN_IN, bearer_cookie, is_hx, language, navigate, sensitive,
    unavailable,
};

async fn current(
    web: &IdentityWeb,
    headers: &HeaderMap,
) -> Result<Option<AccountView>, DomainError> {
    let bearer = bearer_cookie(headers, SESSION);
    web.services.access().execute(bearer.as_ref()).await
}

/// Require current end-user authority for a personal read. Mutating services must also
/// authorize their own write transaction rather than rely on the request's account view.
pub async fn require_user(
    State(web): State<IdentityWeb>,
    mut request: Request,
    next: Next,
) -> Response {
    let response = match current(&web, request.headers()).await {
        Ok(Some(account)) => {
            request.extensions_mut().insert(account);
            next.run(request).await
        }
        Ok(None) => StatusCode::UNAUTHORIZED.into_response(),
        Err(_) => unavailable(),
    };
    sensitive(response)
}

pub(super) async fn page(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    let account = match current(&web, &headers).await {
        Ok(Some(account)) => account,
        Ok(None) => return navigate(SIGN_IN, false),
        Err(_) => return unavailable(),
    };
    let Some(flow) = bearer_cookie(&headers, FLOW) else {
        return navigate(SIGN_IN, false);
    };
    let locale = account.preferences.locale;
    let theme = account.preferences.theme;
    let (Ok(title), Ok(sign_out), Ok(privacy), Ok(csrf)) = (
        web.catalog.format(locale, "identity-account", &[]),
        web.catalog.format(locale, "identity-sign-out", &[]),
        web.catalog.format(locale, "identity-privacy-title", &[]),
        web.csrf_token(&flow).await,
    ) else {
        return unavailable();
    };
    let (lang, dir) = language(locale);
    AccountPage {
        title,
        sign_out,
        privacy,
        csrf,
        lang,
        dir,
        theme: theme.as_str(),
    }
    .render()
    .map_or_else(|_| unavailable(), |body| Html(body).into_response())
}

// Mounted behind the same bounded, exact-origin, browser-bound CSRF middleware as sign-in.
pub(super) async fn sign_out(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    let response = || navigate(SIGN_IN, is_hx(&headers));
    let Some(bearer) = bearer_cookie(&headers, SESSION) else {
        return response();
    };
    match (SignOut {
        access: web.services.access(),
    })
    .execute(&bearer)
    .await
    {
        Ok(true) => {
            let mut response = response();
            let mut cookie = HeaderValue::from_static(
                "__Host-tankhor_user_session=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax",
            );
            cookie.set_sensitive(true);
            response.headers_mut().append(header::SET_COOKIE, cookie);
            response
        }
        Ok(false) => response(),
        Err(_) => unavailable(),
    }
}

#[derive(Template)]
#[template(path = "identity/account.html")]
struct AccountPage {
    title: String,
    sign_out: String,
    privacy: String,
    csrf: String,
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
}
