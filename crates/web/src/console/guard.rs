//! Reusable current-authority middleware for HTML and local API documentation.

use admin::{application::console_access::VerifyConsoleAccess, domain::secrets::SecretBytes};
use axum::{
    body::Body,
    extract::State,
    http::{Request, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use super::ConsoleServices;
use crate::{
    api::problem::{ProblemDetails, ProblemResponse},
    security::CookieKind,
};

fn anonymous_navigation(
    request: &Request<Body>,
    cookies: crate::security::CookieSecurityPolicy,
) -> Option<Response> {
    use axum::http::Method;
    let path = request.uri().path();
    let headers = request.headers();
    if !matches!(*request.method(), Method::GET | Method::HEAD)
        || !super::auth::is_console_page(path)
        || headers.contains_key("hx-request")
        || headers
            .get("sec-fetch-mode")
            .is_some_and(|v| v != "navigate")
        || headers
            .get("sec-fetch-dest")
            .is_some_and(|v| v != "document")
        || super::auth::cookie(headers, CookieKind::AdminSession.cookie_name(cookies)).is_some()
    {
        return None;
    }
    let html = headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .any(|media| {
            let mut params = media.split(';').map(str::trim);
            params
                .next()
                .is_some_and(|ty| ty.eq_ignore_ascii_case("text/html"))
                && params.all(|p| {
                    let Some((key, value)) = p.split_once('=') else {
                        return false;
                    };
                    !key.trim().eq_ignore_ascii_case("q")
                        || value
                            .trim()
                            .parse::<f32>()
                            .is_ok_and(|q| q > 0.0 && q <= 1.0)
                })
        });
    html.then(|| {
        (
            StatusCode::TEMPORARY_REDIRECT,
            [
                (
                    header::LOCATION,
                    format!(
                        "/console/sign-in?return={}",
                        super::auth::encode_query(path)
                    ),
                ),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
        )
            .into_response()
    })
}

/// Negotiate only the anonymous document response. All other requests continue to their original guards.
pub async fn console_navigation(
    State(cookies): State<crate::security::CookieSecurityPolicy>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if let Some(response) = anonymous_navigation(&request, cookies) {
        return response;
    }
    next.run(request).await
}

/// Ports and cookie policy needed to recheck current administrator authority.
#[derive(Clone)]
pub struct AdminGuard {
    services: ConsoleServices,
    cookies: crate::security::CookieSecurityPolicy,
}

impl AdminGuard {
    #[must_use]
    pub fn new(services: ConsoleServices, cookies: crate::security::CookieSecurityPolicy) -> Self {
        Self { services, cookies }
    }
}

/// Verify the presented session through the application service on every request.
pub async fn require_admin(
    State(guard): State<AdminGuard>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    if let Some(response) = anonymous_navigation(&request, guard.cookies) {
        return response;
    }
    let path = request.uri().path().to_owned();
    let is_api = path.starts_with("/api/");
    let token = super::auth::cookie(
        request.headers(),
        CookieKind::AdminSession.cookie_name(guard.cookies),
    );
    let actor = match token {
        Some(token) => (VerifyConsoleAccess {
            uow: guard.services.uow.as_ref(),
            admins: guard.services.admins.as_ref(),
            sessions: guard.services.sessions.as_ref(),
            authenticator: guard.services.authenticator.as_ref(),
            clock: guard.services.clock.as_ref(),
        })
        .execute(SecretBytes::new(token.as_bytes().to_vec()))
        .await
        .ok(),
        None => None,
    };
    if let Some(actor) = actor {
        request.extensions_mut().insert(actor);
        return next.run(request).await;
    }
    if is_api {
        let (status, details) = ProblemDetails::unauthorized(path);
        let mut response = ProblemResponse::new(status, details).into_response();
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        response
    } else {
        (
            StatusCode::UNAUTHORIZED,
            [(header::CACHE_CONTROL, "no-store")],
        )
            .into_response()
    }
}
