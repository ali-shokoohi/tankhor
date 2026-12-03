#[path = "support/identity.rs"]
mod support;

use std::sync::Arc;

use axum::http::{HeaderValue, Method, StatusCode, header};
use identity::ports::SubmissionOutcome::{Accepted, Unavailable};
use scraper::{Html, Selector};
use support::{Browser, Fixture, PHONE, Page, SITE};
use time::Duration;
use web::identity::signin::{AccountDestinations, TrustedNetwork};

const SIGN_IN: &str = "/sign-in";
const SEND: &str = "/sign-in/send";
const RESEND: &str = "/sign-in/resend";
const VERIFY: &str = "/sign-in/verify";
const CANCEL: &str = "/sign-in/cancel";
const ACCOUNT: &str = "/account";

fn fixture(outcomes: &[identity::ports::SubmissionOutcome]) -> Fixture {
    Fixture::new(Arc::new(AccountDestinations), outcomes)
}

fn sensitive(page: &Page) {
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
    assert!(
        page.headers[header::VARY]
            .to_str()
            .unwrap()
            .split(',')
            .any(|header| header.trim().eq_ignore_ascii_case("hx-request"))
    );
}

fn check_panel(page: &Page, hx: bool) {
    sensitive(page);
    assert_eq!(
        page.html.to_ascii_lowercase().contains("<!doctype html>"),
        !hx
    );
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse("#identity-signin[hx-history='false']").unwrap())
            .next()
            .is_some()
    );
    assert!(!page.html.contains("https://evil.example"));
}

fn error(page: &Page, hx: bool, status: StatusCode, id: &str) {
    assert_eq!(page.status, status);
    check_panel(page, hx);
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse(&format!("[role=alert][data-error='{id}']")).unwrap())
            .next()
            .is_some()
    );
}

fn cookie(page: &Page, name: &str) -> String {
    let value = page
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|value| value.to_str().ok()?.strip_prefix(name))
        .expect("expected host-only cookie");
    for attribute in ["; Path=/", "; Secure", "; HttpOnly", "; SameSite=Lax"] {
        assert!(value.contains(attribute));
    }
    assert!(!value.to_ascii_lowercase().contains("domain="));
    value.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn signin_rotates_csrf_and_opens_the_same_protected_account() {
    for hx in [false, true] {
        let fixture = fixture(&[Accepted, Accepted]);
        let app = fixture.web.router();
        let mut browser = Browser::default();
        assert_eq!(
            browser
                .request(&app, Method::GET, ACCOUNT, hx, String::new())
                .await
                .status,
            StatusCode::SEE_OTHER
        );
        let prompt = browser
            .request(
                &app,
                Method::GET,
                "/sign-in?next=https://evil.example",
                hx,
                String::new(),
            )
            .await;
        check_panel(&prompt, hx);
        assert_eq!(prompt.status, StatusCode::OK);
        let identity_cookie = cookie(&prompt, "__Host-tankhor_identity_flow=");
        assert!(fixture.primary.captured().is_empty());
        let sent = browser
            .request(
                &app,
                Method::POST,
                SEND,
                hx,
                prompt.form(SEND, &[("phone", PHONE)]),
            )
            .await;
        assert_eq!(sent.status, StatusCode::OK);
        check_panel(&sent, hx);
        let doc = Html::parse_document(&sent.html);
        assert!(
            doc.select(&Selector::parse("[data-retry-seconds='10']").unwrap())
                .next()
                .is_some()
        );
        let wait = browser
            .request(&app, Method::POST, RESEND, hx, sent.form(RESEND, &[]))
            .await;
        error(&wait, hx, StatusCode::TOO_MANY_REQUESTS, "wait");
        assert_eq!(fixture.primary.captured().len(), 1);
        fixture.clock.advance(Duration::seconds(10));
        let resend = browser
            .request(&app, Method::POST, RESEND, hx, wait.form(RESEND, &[]))
            .await;
        assert_eq!(resend.status, StatusCode::OK);
        assert_eq!(fixture.primary.captured().len(), 2);
        let form = resend.form(VERIFY, &[("code", &fixture.latest_code())]);
        let verified = browser
            .request(&app, Method::POST, VERIFY, hx, form.clone())
            .await;
        sensitive(&verified);
        assert_ne!(
            cookie(&verified, "__Host-tankhor_identity_flow="),
            identity_cookie
        );
        assert!(!cookie(&verified, "__Host-tankhor_user_session=").is_empty());
        assert_eq!(
            verified.status,
            if hx {
                StatusCode::OK
            } else {
                StatusCode::SEE_OTHER
            }
        );
        assert_eq!(
            verified.headers[if hx { "HX-Redirect" } else { "location" }],
            ACCOUNT
        );
        assert!(verified.html.is_empty());
        assert_eq!(
            browser
                .request(&app, Method::POST, VERIFY, hx, form)
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        let page = browser
            .request(&app, Method::GET, ACCOUNT, hx, String::new())
            .await;
        assert_eq!(page.status, StatusCode::OK);
        assert!(page.html.contains("id=\"identity-account\""));
        assert!(!page.html.contains(PHONE));
        assert!(fixture.secondary.captured().is_empty());
    }
}

#[tokio::test]
async fn guest_signin_posts_require_browser_csrf_and_trusted_origin() {
    let fixture = fixture(&[Accepted]);
    let app = fixture.web.router();
    for hx in [false, true] {
        let mut browser = Browser::default();
        let prompt = browser
            .request(&app, Method::GET, SIGN_IN, hx, String::new())
            .await;
        let form = prompt.form(SEND, &[("phone", PHONE)]);
        for route in [SEND, RESEND, VERIFY, CANCEL] {
            let denied_origin = browser
                .request_with(&app, Method::POST, route, hx, form.clone(), |request| {
                    request.headers_mut().insert(
                        header::ORIGIN,
                        HeaderValue::from_static("https://other.example.test"),
                    );
                })
                .await;
            assert_eq!(denied_origin.status, StatusCode::FORBIDDEN);
            sensitive(&denied_origin);
            let denied_token = browser
                .request(&app, Method::POST, route, hx, "csrf=wrong".into())
                .await;
            assert_eq!(denied_token.status, StatusCode::FORBIDDEN);
            let mut other = Browser::default();
            assert_eq!(
                other
                    .request(&app, Method::POST, route, hx, form.clone())
                    .await
                    .status,
                StatusCode::FORBIDDEN
            );
        }
        let missing_network = browser
            .request_with(&app, Method::POST, SEND, hx, form, |request| {
                request.extensions_mut().remove::<TrustedNetwork>();
                request
                    .headers_mut()
                    .insert("x-forwarded-for", HeaderValue::from_static("127.0.0.1"));
            })
            .await;
        assert_eq!(missing_network.status, StatusCode::FORBIDDEN);
    }
    assert!(fixture.primary.captured().is_empty());
    let mut browser = Browser::default();
    let prompt = browser
        .request(&app, Method::GET, SIGN_IN, false, String::new())
        .await;
    let sent = browser
        .request_with(
            &app,
            Method::POST,
            SEND,
            false,
            prompt.form(SEND, &[("phone", PHONE)]),
            |request| {
                request.headers_mut().remove(header::ORIGIN);
                request.headers_mut().insert(
                    header::REFERER,
                    HeaderValue::from_static(concat!("https://shop.example.test", "/sign-in")),
                );
            },
        )
        .await;
    assert_eq!(SITE, "https://shop.example.test");
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(fixture.primary.captured().len(), 1);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one clock-controlled journey through distinct errors and cancellation"
)]
async fn signin_errors_are_distinct_accessible_and_keep_retry_or_cancel() {
    for hx in [false, true] {
        let fixture = fixture(&[Accepted, Accepted, Unavailable]);
        let app = fixture.web.router();
        let mut browser = Browser::default();
        let prompt = browser
            .request(&app, Method::GET, SIGN_IN, hx, String::new())
            .await;
        let invalid = browser
            .request(
                &app,
                Method::POST,
                SEND,
                hx,
                prompt.form(SEND, &[("phone", "invalid")]),
            )
            .await;
        error(
            &invalid,
            hx,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid-number",
        );
        let sent = browser
            .request(
                &app,
                Method::POST,
                SEND,
                hx,
                invalid.form(SEND, &[("phone", PHONE)]),
            )
            .await;
        let actual = fixture.latest_code();
        let wrong = if actual == "000000" {
            "111111"
        } else {
            "000000"
        };
        let rejected = browser
            .request(
                &app,
                Method::POST,
                VERIFY,
                hx,
                sent.form(VERIFY, &[("code", wrong)]),
            )
            .await;
        error(
            &rejected,
            hx,
            StatusCode::UNPROCESSABLE_ENTITY,
            "wrong-code",
        );
        let exhausted = browser
            .request(
                &app,
                Method::POST,
                VERIFY,
                hx,
                rejected.form(VERIFY, &[("code", wrong)]),
            )
            .await;
        error(
            &exhausted,
            hx,
            StatusCode::TOO_MANY_REQUESTS,
            "attempts-exhausted",
        );
        assert!(!exhausted.html.contains(&actual));
        fixture.clock.advance(Duration::seconds(10));
        let resent = browser
            .request(&app, Method::POST, RESEND, hx, exhausted.form(RESEND, &[]))
            .await;
        assert_eq!(resent.status, StatusCode::OK);
        fixture.clock.advance(Duration::minutes(2));
        let expired = browser
            .request(
                &app,
                Method::POST,
                VERIFY,
                hx,
                resent.form(VERIFY, &[("code", &fixture.latest_code())]),
            )
            .await;
        error(&expired, hx, StatusCode::GONE, "expired-code");
        let failed = browser
            .request(&app, Method::POST, RESEND, hx, expired.form(RESEND, &[]))
            .await;
        error(&failed, hx, StatusCode::SERVICE_UNAVAILABLE, "send-failed");
        let cancelled = browser
            .request(&app, Method::POST, CANCEL, hx, failed.form(CANCEL, &[]))
            .await;
        assert_eq!(
            cancelled.status,
            if hx {
                StatusCode::OK
            } else {
                StatusCode::SEE_OTHER
            }
        );
        assert_eq!(
            cancelled.headers[if hx { "HX-Redirect" } else { "location" }],
            "/"
        );
        assert_eq!(fixture.secondary.captured().len(), 1);
    }
}

#[tokio::test]
async fn signin_template_structure_has_no_sensitive_snapshot_values() {
    let fixture = fixture(&[]);
    let app = fixture.web.router();
    let page = Browser::default()
        .request(&app, Method::GET, SIGN_IN, false, String::new())
        .await;
    let doc = Html::parse_document(&page.html);
    let mut outline = Vec::new();
    for node in doc.select(&Selector::parse("html, #identity-signin, h1, form, label").unwrap()) {
        let attrs = ["lang", "dir", "id", "hx-history", "method", "action", "for"];
        let properties = attrs
            .into_iter()
            .filter_map(|key| {
                node.value()
                    .attr(key)
                    .map(|value| format!(" {key}={value}"))
            })
            .collect::<String>();
        outline.push(format!("{}{properties}", node.value().name()));
    }
    insta::assert_snapshot!(outline.join("\n"), @"
    html lang=en dir=ltr
    main id=identity-signin hx-history=false
    h1
    form method=post action=/sign-in/send
    label for=identity-phone
    form method=post action=/sign-in/cancel
    ");
}
