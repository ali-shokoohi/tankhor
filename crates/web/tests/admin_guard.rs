mod support;

use std::sync::Arc;

use admin::{
    application::recover_admin::{RecoverAdmin, RecoverAdminInput},
    domain::{audit::ReasonCode, secrets::SecretBytes},
    ports::admin_authenticator::{AdminAuthenticator, TokenPurpose},
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    middleware,
    response::IntoResponse,
    routing::get,
};
use support::{Fixture, seed_console_session};
use testkit::fakes::health_probe::FakeHealthProbe;
use tower::ServiceExt;
use web::{
    api::docs::build_api_and_docs_router_admin,
    console::guard::{AdminGuard, require_admin},
    security::{CookieKind, CookieSecurityPolicy},
};

#[tokio::test]
async fn anonymous_document_navigation_redirects_without_disclosing_protected_content() {
    let fixture = Fixture::new();
    let guard = AdminGuard::new(fixture.services.clone(), CookieSecurityPolicy::production());
    let app = Router::new()
        .route(
            "/console/audit",
            get(|| async { "private audit row" }).post(|| async { "private write" }),
        )
        .layer(middleware::from_fn_with_state(guard, require_admin));
    for (method, accept, partial, redirect) in [
        ("GET", "text/html", false, true),
        ("HEAD", "text/html", false, true),
        ("POST", "text/html", false, false),
        ("GET", "application/json", false, false),
        ("GET", "text/html", true, false),
        ("GET", "text/html;q=0", false, false),
    ] {
        let mut req = Request::builder()
            .method(method)
            .uri("/console/audit?proof=private-canary")
            .header(header::ACCEPT, accept)
            .header(header::HOST, "untrusted.invalid")
            .header("x-forwarded-host", "untrusted.invalid");
        if partial {
            req = req.header("hx-request", "true");
        }
        let res = app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        if redirect {
            assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(
                res.headers()[header::LOCATION],
                "/console/sign-in?return=%2Fconsole%2Faudit"
            );
        } else {
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
            assert!(!res.headers().contains_key(header::LOCATION));
        }
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        assert!(
            axum::body::to_bytes(res.into_body(), 4096)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn only_delivered_console_read_pages_are_return_destinations() {
    use web::console::auth::safe_return_target;
    for value in [
        "/console",
        "/console/settings",
        "/console/flags",
        "/console/audit",
        "/console/settings/upload_max_mb",
    ] {
        assert_eq!(safe_return_target(Some(value)), value);
    }
    for value in [
        "https://untrusted.invalid",
        "//untrusted.invalid",
        "javascript:test",
        "/consoleevil",
        "/console/sign-in",
        "/console/sign-out",
        "/console/preferences",
        "/console/settings/upload_max_mb/drafts",
        "/console/%2f%2fother",
        "/console/../other",
        "/console/\\foo",
        "/console/%zz",
        "/console/audit?token=canary",
        "/console/audit\r\n",
    ] {
        assert_eq!(
            safe_return_target(Some(value)),
            "/console/admins",
            "{value:?}"
        );
    }
}

#[tokio::test]
async fn anonymous_read_pages_in_delivered_routers_redirect_to_sign_in() {
    let fixture = Fixture::new();
    let cookies = CookieSecurityPolicy::production();
    let app = web::console::access_router(
        fixture.services.clone(),
        fixture.catalog(),
        fixture.csrf(),
        cookies,
    )
    .merge(web::console::registry_router(
        fixture.services.clone(),
        fixture.csrf(),
        cookies,
    ));
    for page in ["audit", "settings", "flags", "admins"] {
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/console/{page}"))
                    .header(header::ACCEPT, "text/html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT, "{page}");
        assert_eq!(
            res.headers()[header::LOCATION],
            format!("/console/sign-in?return=%2Fconsole%2F{page}")
        );
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        assert!(
            axum::body::to_bytes(res.into_body(), 4096)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn production_docs_and_assets_require_admin() {
    let fixture = Fixture::new();
    fixture.store.seed(|state| state.health_ready = true);
    let admin = fixture.services.ids.next_admin_id().await.unwrap();
    let session = fixture.services.ids.next_session_id().await.unwrap();
    let token = seed_console_session(&fixture, admin, session).await;
    let cookies = CookieSecurityPolicy::production();
    let cookie = format!("{}={token}", CookieKind::AdminSession.cookie_name(cookies));
    let protected = Router::new()
        .route(
            "/console/protected",
            get(|| async { StatusCode::OK.into_response() }),
        )
        .layer(middleware::from_fn_with_state(
            AdminGuard::new(fixture.services.clone(), cookies),
            require_admin,
        ));
    for token in [None, Some("end-user-session")] {
        let mut request = Request::get("/console/protected");
        if let Some(token) = token {
            request = request.header(
                header::COOKIE,
                format!("{}={token}", CookieKind::AdminSession.cookie_name(cookies)),
            );
        }
        let response = protected
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let allowed = protected
        .clone()
        .oneshot(
            Request::get("/console/protected")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);

    let (docs, _) = build_api_and_docs_router_admin(
        Arc::new(FakeHealthProbe::new(fixture.store.clone())),
        fixture.services.clone(),
        cookies,
    );
    for path in [
        "/api/docs",
        "/api/docs/",
        "/api/docs/swagger-ui.css",
        "/api/v1/openapi.json",
    ] {
        let denied = docs
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(
            denied.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");
        let allowed = docs
            .clone()
            .oneshot(
                Request::get(path)
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            allowed.status().is_success() || allowed.status().is_redirection(),
            "{path}: {}",
            allowed.status()
        );
    }

    let other = fixture.services.ids.next_admin_id().await.unwrap();
    let other_session = fixture.services.ids.next_session_id().await.unwrap();
    let other_token = seed_console_session(&fixture, other, other_session).await;
    let actor = fixture
        .authenticator
        .token_digest(TokenPurpose::Session, SecretBytes::new(token.into_bytes()))
        .await
        .unwrap();
    RecoverAdmin {
        uow: fixture.services.uow.as_ref(),
        admins: fixture.services.admins.as_ref(),
        credentials: fixture.services.credentials.as_ref(),
        sessions: fixture.services.sessions.as_ref(),
        otp: fixture.services.otps.as_ref(),
        audit: fixture.services.audit.as_ref(),
        clock: fixture.services.clock.as_ref(),
        ids: fixture.services.ids.as_ref(),
        policy: &fixture.services.policy,
    }
    .execute(RecoverAdminInput {
        actor,
        target: other,
        reason: Some(ReasonCode::AdminRecovery),
    })
    .await
    .unwrap();
    let stale_cookie = format!(
        "{}={other_token}",
        CookieKind::AdminSession.cookie_name(cookies)
    );
    let stale = protected
        .oneshot(
            Request::get("/console/protected")
                .header(header::COOKIE, stale_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::UNAUTHORIZED);
}
