mod support;

use std::fmt::Write as _;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, HeaderValue, Request, Response, StatusCode, header},
};
use kernel::locale::{Locale, Theme};
use scraper::{Html, Selector};
use support::{CSRF, Fixture, ORIGIN};
use tower::ServiceExt;
use web::{
    console::preferences::{preferences_router, stored_preferences},
    security::{CookieKind, CookieSecurityPolicy, CsrfContext, format_cookie_header},
};

const SECRET_CANARIES: [&str; 6] = [
    "otp-canary-424242",
    "credential-canary-assertion",
    "session-canary-token",
    "phone-canary-09120000000",
    "totp-canary-secret",
    "unknown-canary-field",
];

fn app(fixture: &Fixture) -> Router {
    preferences_router(fixture.csrf(), CookieSecurityPolicy::production())
}

fn post(body: String) -> Request<Body> {
    Request::post("/console/preferences")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .extension(CsrfContext::new(CSRF))
        .body(Body::from(body))
        .unwrap()
}

async fn text(response: Response<Body>) -> String {
    String::from_utf8(
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

fn location(response: &Response<Body>) -> String {
    response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned()
}

fn query_pairs(location: &str) -> Vec<&str> {
    location
        .split_once('?')
        .map_or(Vec::new(), |(_, query)| query.split('&').collect())
}

#[tokio::test]
async fn language_and_theme_switch_preserve_unsaved_input() {
    let fixture = Fixture::new();
    let before = fixture.store.try_read_committed().unwrap().clone();
    let body = format!(
        "csrf_token={CSRF}&lang=fa&theme=dark&return_to=/console/changes/change-7\
         &value=42&formats=csv&formats=json&expected_head=head-7&revision=3\
         &code={}&credential={}&session={}&phone={}&totp_secret={}&unknown_field={}",
        SECRET_CANARIES[0],
        SECRET_CANARIES[1],
        SECRET_CANARIES[2],
        SECRET_CANARIES[3],
        SECRET_CANARIES[4],
        SECRET_CANARIES[5],
    );

    let response = app(&fixture).oneshot(post(body)).await.unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let target = location(&response);
    assert!(
        target.starts_with("/console/changes/change-7?"),
        "unexpected location {target}"
    );
    let pairs = query_pairs(&target);
    for expected in [
        "lang=fa",
        "theme=dark",
        "value=42",
        "formats=csv",
        "formats=json",
        "expected_head=head-7",
        "revision=3",
    ] {
        assert!(pairs.contains(&expected), "{expected} missing in {target}");
    }
    for canary in SECRET_CANARIES {
        assert!(!target.contains(canary), "{canary} leaked into redirect");
    }
    assert!(!target.contains("csrf_token") && !target.contains(CSRF));

    let cookies = CookieSecurityPolicy::production();
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert_eq!(
        set_cookie,
        format_cookie_header(CookieKind::Preference, "fa-dark", cookies).unwrap()
    );
    for canary in SECRET_CANARIES {
        assert!(!set_cookie.contains(canary));
    }

    let after = fixture.store.try_read_committed().unwrap().clone();
    assert_eq!(before.changes.len(), after.changes.len());
    assert_eq!(before.settings.len(), after.settings.len());
    assert_eq!(before.setting_history.len(), after.setting_history.len());
    assert_eq!(before.audit_entries.len(), after.audit_entries.len());
    assert_eq!(before.approvals.len(), after.approvals.len());
}

#[tokio::test]
async fn stored_preference_cookie_restores_manual_choice() {
    let cookies = CookieSecurityPolicy::production();
    for (locale, theme, value) in [
        (Locale::Fa, Theme::Light, "fa-light"),
        (Locale::En, Theme::Dark, "en-dark"),
        (Locale::Fa, Theme::System, "fa-system"),
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!(
                "other=1; {}={value}",
                CookieKind::Preference.cookie_name(cookies)
            ))
            .unwrap(),
        );
        let stored = stored_preferences(&headers, cookies).expect("stored preference");
        assert_eq!((stored.locale(), stored.theme()), (locale, theme));
    }

    let mut absent = HeaderMap::new();
    assert!(stored_preferences(&absent, cookies).is_none());
    for tampered in ["de-dark", "fa-sepia", "fa", "fa-dark-extra", "", "FA-DARK"] {
        absent.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!(
                "{}={tampered}",
                CookieKind::Preference.cookie_name(cookies)
            ))
            .unwrap(),
        );
        assert!(
            stored_preferences(&absent, cookies).is_none(),
            "tampered cookie {tampered:?} must be ignored"
        );
    }
}

#[tokio::test]
async fn preference_post_requires_csrf_and_exact_origin() {
    let fixture = Fixture::new();
    let valid = format!("csrf_token={CSRF}&lang=en&theme=light");

    let missing_token = app(&fixture)
        .oneshot(post("lang=en&theme=light".into()))
        .await
        .unwrap();
    let wrong_token = app(&fixture)
        .oneshot(post("csrf_token=forged&lang=en&theme=light".into()))
        .await
        .unwrap();
    let wrong_origin = app(&fixture)
        .oneshot(
            Request::post("/console/preferences")
                .header(header::ORIGIN, "https://evil.test")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .extension(CsrfContext::new(CSRF))
                .body(Body::from(valid.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    let no_origin = app(&fixture)
        .oneshot(
            Request::post("/console/preferences")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .extension(CsrfContext::new(CSRF))
                .body(Body::from(valid.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    let no_context = app(&fixture)
        .oneshot(
            Request::post("/console/preferences")
                .header(header::ORIGIN, ORIGIN)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(valid))
                .unwrap(),
        )
        .await
        .unwrap();

    for response in [
        missing_token,
        wrong_token,
        wrong_origin,
        no_origin,
        no_context,
    ] {
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response.headers().get(header::SET_COOKIE).is_none());
        assert!(response.headers().get(header::LOCATION).is_none());
    }
}

#[tokio::test]
async fn invalid_choice_renders_422_with_safe_fields_and_no_secrets() {
    let fixture = Fixture::new();
    let raw = "\"><script>alert(1)</script>";
    let body = format!(
        "csrf_token={CSRF}&lang=de&theme=sepia&return_to=/console/settings\
         &value=%22%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E&expected_head=head-9\
         &code={}&credential={}",
        SECRET_CANARIES[0], SECRET_CANARIES[1],
    );

    let response = app(&fixture).oneshot(post(body)).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    assert!(response.headers().get(header::LOCATION).is_none());
    let html = text(response).await;
    for canary in SECRET_CANARIES {
        assert!(!html.contains(canary), "{canary} reflected");
    }
    assert!(!html.contains("<script>alert(1)"));

    let doc = Html::parse_document(&html);
    let select = |css: &str| Selector::parse(css).unwrap();
    assert_eq!(doc.select(&select("h1")).count(), 1);
    let root = doc.select(&select("html")).next().unwrap();
    assert!(root.value().attr("lang").is_some() && root.value().attr("dir").is_some());
    assert!(doc.select(&select("[role=alert]")).next().is_some());
    let carried = |name: &str| {
        doc.select(&select(&format!("input[type=hidden][name={name}]")))
            .next()
            .and_then(|input| input.value().attr("value"))
            .map(str::to_owned)
    };
    assert_eq!(carried("value").as_deref(), Some(raw));
    assert_eq!(carried("expected_head").as_deref(), Some("head-9"));
    assert_eq!(carried("csrf_token").as_deref(), Some(CSRF));
    assert_eq!(carried("return_to").as_deref(), Some("/console/settings"));
    assert!(carried("code").is_none() && carried("credential").is_none());
    assert!(doc.select(&select("select[name=lang]")).next().is_some());
    assert!(doc.select(&select("select[name=theme]")).next().is_some());
}

#[tokio::test]
async fn unsafe_return_destinations_fall_back_to_console_root() {
    let fixture = Fixture::new();
    for hostile in [
        "//evil.test/x",
        "https://evil.test/x",
        "/\\evil.test",
        "/console/../admin",
        "/other",
        "console",
        "/console%0d%0aSet-Cookie:x=1",
        "/console?next=https://evil.test",
        "",
    ] {
        let encoded = hostile.bytes().fold(String::new(), |mut acc, byte| {
            write!(acc, "%{byte:02X}").unwrap();
            acc
        });
        let response = app(&fixture)
            .oneshot(post(format!(
                "csrf_token={CSRF}&lang=en&theme=system&return_to={encoded}"
            )))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{hostile:?}");
        let target = location(&response);
        assert!(
            target.starts_with("/console?"),
            "{hostile:?} produced {target}"
        );
        assert!(!target.contains("evil") && !target.contains('\n'));
    }

    let missing = app(&fixture)
        .oneshot(post(format!("csrf_token={CSRF}&lang=en&theme=system")))
        .await
        .unwrap();
    assert!(location(&missing).starts_with("/console?"));
}

#[tokio::test]
async fn preference_route_is_post_only() {
    let fixture = Fixture::new();
    let response = app(&fixture)
        .oneshot(
            Request::get("/console/preferences")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}
