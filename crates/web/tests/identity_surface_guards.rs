#[path = "support/identity.rs"]
mod identity_fixture;
mod support;

use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, Method, StatusCode, header},
    middleware,
    routing::get,
};
use identity::ports::SubmissionOutcome::Accepted;
use identity_fixture::{Browser, Fixture, PHONE};
use time::Duration;
use web::{
    console::guard::{AdminGuard, require_admin},
    identity::{
        account::require_user,
        signin::{AccountDestinations, SESSION},
    },
    security::{CookieKind, CookieSecurityPolicy},
};

const SURFACES: [&str; 4] = [
    "/test/landing",
    "/test/try-on",
    "/test/studio",
    "/test/wallet",
];
const SIGN_OUT: &str = "/account/sign-out";
const CONSOLE: &str = "/test/console";

fn fixture() -> Fixture {
    Fixture::new(Arc::new(AccountDestinations), &[Accepted; 3])
}

fn app(fixture: &Fixture, admin: &support::Fixture) -> Router {
    let mut test_surfaces = Router::new();
    for path in SURFACES {
        test_surfaces = test_surfaces.route(path, get(|| async { "private user content" }));
    }
    let admin_guard = AdminGuard::new(admin.services.clone(), CookieSecurityPolicy::production());
    fixture
        .web
        .router()
        .merge(test_surfaces.layer(middleware::from_fn_with_state(
            fixture.web.clone(),
            require_user,
        )))
        .merge(
            Router::new()
                .route(CONSOLE, get(|| async { "private Console content" }))
                .layer(middleware::from_fn_with_state(admin_guard, require_admin)),
        )
}

async fn sign_in(fixture: &Fixture, app: &Router, browser: &mut Browser) {
    let page = browser
        .request(app, Method::GET, "/sign-in", false, String::new())
        .await;
    let send = "/sign-in/send";
    let page = browser
        .request(
            app,
            Method::POST,
            send,
            false,
            page.form(send, &[("phone", PHONE)]),
        )
        .await;
    let verify = "/sign-in/verify";
    let page = browser
        .request(
            app,
            Method::POST,
            verify,
            false,
            page.form(verify, &[("code", &fixture.latest_code())]),
        )
        .await;
    assert_eq!(page.status, StatusCode::SEE_OTHER);
    assert_eq!(page.headers[header::LOCATION], "/account");
    assert!(fixture.secondary.captured().is_empty());
}

async fn check_surfaces(app: &Router, browser: &mut Browser, active: bool) {
    for path in SURFACES {
        for hx in [false, true] {
            let page = browser
                .request(app, Method::GET, path, hx, String::new())
                .await;
            assert_eq!(
                page.status,
                if active {
                    StatusCode::OK
                } else {
                    StatusCode::UNAUTHORIZED
                },
                "{path}"
            );
            assert_eq!(page.html.contains("private user content"), active);
            assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
        }
    }
}

#[tokio::test]
async fn studio_signout_denies_tryon_guard_only_in_same_browser() {
    let fixture = fixture();
    let app = app(&fixture, &support::Fixture::new());
    let (mut a, mut b) = (Browser::default(), Browser::default());
    sign_in(&fixture, &app, &mut a).await;
    fixture.clock.advance(Duration::seconds(10));
    sign_in(&fixture, &app, &mut b).await;
    check_surfaces(&app, &mut a, true).await;
    check_surfaces(&app, &mut b, true).await;

    let page = a
        .request(&app, Method::GET, "/account", false, String::new())
        .await;
    let form = page.form(SIGN_OUT, &[]);
    for hx in [false, true] {
        let denied = a
            .request_with(&app, Method::POST, SIGN_OUT, hx, form.clone(), |request| {
                request.headers_mut().insert(
                    header::ORIGIN,
                    HeaderValue::from_static("https://other.example.test"),
                );
            })
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert!(!denied.headers.contains_key(header::SET_COOKIE));
        let denied = a
            .request(
                &app,
                Method::POST,
                SIGN_OUT,
                hx,
                page.form(SIGN_OUT, &[("csrf_token", "unrelated-token")]),
            )
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert!(!denied.headers.contains_key(header::SET_COOKIE));
    }
    check_surfaces(&app, &mut a, true).await;
    let signed_out = a.request(&app, Method::POST, SIGN_OUT, true, form).await;
    assert_eq!(signed_out.status, StatusCode::OK);
    assert_eq!(signed_out.headers["HX-Redirect"], "/sign-in");
    let clear: Vec<_> = signed_out
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .collect();
    assert_eq!(clear.len(), 1);
    let clear = clear[0].to_str().unwrap();
    assert!(clear.starts_with(&format!("{SESSION}=;")));
    for attribute in ["Max-Age=0", "Path=/", "Secure", "HttpOnly", "SameSite=Lax"] {
        assert!(clear.split(';').any(|value| value.trim() == attribute));
    }
    assert!(!clear.contains("Domain="));
    check_surfaces(&app, &mut a, false).await;
    check_surfaces(&app, &mut b, true).await;

    fixture.clock.advance(Duration::seconds(10));
    sign_in(&fixture, &app, &mut a).await;
    check_surfaces(&app, &mut a, true).await;
    check_surfaces(&app, &mut b, true).await;
    let page = a
        .request(&app, Method::GET, "/account", false, String::new())
        .await;
    let signed_out = a
        .request(
            &app,
            Method::POST,
            SIGN_OUT,
            false,
            page.form(SIGN_OUT, &[]),
        )
        .await;
    assert_eq!(signed_out.status, StatusCode::SEE_OTHER);
    assert_eq!(signed_out.headers[header::LOCATION], "/sign-in");
    check_surfaces(&app, &mut a, false).await;
    check_surfaces(&app, &mut b, true).await;
}

#[tokio::test]
async fn console_cookie_and_user_cookie_are_not_interchangeable() {
    let fixture = fixture();
    let admin = support::Fixture::new();
    let app = app(&fixture, &admin);
    let mut user = Browser::default();
    sign_in(&fixture, &app, &mut user).await;
    let page = user
        .request(&app, Method::GET, CONSOLE, true, String::new())
        .await;
    assert_eq!(page.status, StatusCode::UNAUTHORIZED);
    assert!(!page.html.contains("private Console content"));

    let admin_id = admin.services.ids.next_admin_id().await.unwrap();
    let session_id = admin.services.ids.next_session_id().await.unwrap();
    let token = support::seed_console_session(&admin, admin_id, session_id).await;
    let cookie_name = CookieKind::AdminSession.cookie_name(CookieSecurityPolicy::production());
    let cookie = HeaderValue::from_str(&format!("{cookie_name}={token}")).unwrap();
    let mut staff = Browser::default();
    for path in std::iter::once(CONSOLE).chain(SURFACES) {
        let page = staff
            .request_with(&app, Method::GET, path, true, String::new(), |request| {
                request.headers_mut().insert(header::COOKIE, cookie.clone());
            })
            .await;
        assert_eq!(
            page.status,
            if path == CONSOLE {
                StatusCode::OK
            } else {
                StatusCode::UNAUTHORIZED
            },
            "{path}"
        );
        assert!(!page.html.contains("private user content"));
    }
}
