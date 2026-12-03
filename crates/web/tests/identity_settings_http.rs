//! T077: HTTP drivers for account settings, the ordinary two-proof phone change and the
//! reviewed support direction. The routes land with T078, so every body here is an intended
//! EXECUTED RED (missing pages/forms), never a compile substitute; the selectors, error ids
//! and status expectations this file fixes are the contract T078 must honor.
#[path = "support/identity.rs"]
mod support;

use std::sync::Arc;

use axum::http::{Method, StatusCode, header};
use identity::ports::SubmissionOutcome::Accepted;
use scraper::{Html, Selector};
use support::{Browser, Fixture, PHONE, Page, SITE};
use web::identity::signin::{AccountDestinations, TrustedNetwork};

const SIGN_IN: &str = "/sign-in";
const SEND: &str = "/sign-in/send";
const VERIFY: &str = "/sign-in/verify";
const SETTINGS: &str = "/account/settings";
const PHONE_PAGE: &str = "/account/phone";
const SEND_OLD: &str = "/account/phone/send-old";
const SEND_NEW: &str = "/account/phone/send-new";
const CONFIRM: &str = "/account/phone/confirm";
const SUPPORT: &str = "/account/phone/support";
const APPROVE: &str = "/account/phone/support/approve";

fn fixture() -> Fixture {
    Fixture::new(Arc::new(AccountDestinations), &[Accepted; 12])
}

fn sensitive(page: &Page) {
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
    assert!(
        page.headers[header::VARY]
            .to_str()
            .unwrap()
            .split(',')
            .any(|value| value.trim().eq_ignore_ascii_case("hx-request"))
    );
}

/// Sign the shared test phone in through the delivered flow and return its browser.
async fn signed_in(fx: &Fixture) -> Browser {
    let app = fx.web.router();
    let mut browser = Browser::default();
    let prompt = browser
        .request(&app, Method::GET, SIGN_IN, false, String::new())
        .await;
    let sent = browser
        .request(
            &app,
            Method::POST,
            SEND,
            false,
            prompt.form(SEND, &[("phone", PHONE)]),
        )
        .await;
    let verified = browser
        .request(
            &app,
            Method::POST,
            VERIFY,
            false,
            sent.form(VERIFY, &[("code", &fx.latest_code())]),
        )
        .await;
    assert_eq!(
        verified.status,
        StatusCode::SEE_OTHER,
        "sign-in precondition"
    );
    browser
}

fn selected(doc: &Html, select: &str, value: &str) -> bool {
    let selector = format!("select[name='{select}'] option[value='{value}'][selected]");
    doc.select(&Selector::parse(&selector).unwrap())
        .next()
        .is_some()
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn account_preferences_need_no_profile_and_preserve_input() {
    let fx = fixture();
    let app = fx.web.router();
    let mut browser = signed_in(&fx).await;

    // The settings page renders both controls for the signed-in account only.
    let page = browser
        .request(&app, Method::GET, SETTINGS, false, String::new())
        .await;
    assert_eq!(page.status, StatusCode::OK, "settings page must render");
    sensitive(&page);
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse("html[lang='fa'][dir='rtl']").unwrap())
            .next()
            .is_some(),
        "a fresh account stores the product default locale (fa/rtl)"
    );
    assert!(
        doc.select(&Selector::parse("html[lang='en']").unwrap())
            .next()
            .is_none()
    );
    assert!(
        doc.select(&Selector::parse("h1").unwrap()).next().is_some(),
        "one page heading"
    );
    assert!(
        doc.select(&Selector::parse(&format!("form[action='{SETTINGS}']")).unwrap())
            .next()
            .is_some()
    );
    assert!(
        doc.select(&Selector::parse("select[name='locale']").unwrap())
            .next()
            .is_some()
    );
    assert!(
        doc.select(&Selector::parse("select[name='theme']").unwrap())
            .next()
            .is_some()
    );
    assert!(
        !page.html.contains("profile"),
        "settings must never fetch profile data"
    );

    // Theme round-trip: dark persists and re-renders selected.
    let saved = browser
        .request(
            &app,
            Method::POST,
            SETTINGS,
            false,
            page.form(SETTINGS, &[("locale", "en"), ("theme", "dark")]),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "valid settings save");
    let reread = browser
        .request(&app, Method::GET, SETTINGS, false, String::new())
        .await;
    let doc = Html::parse_document(&reread.html);
    assert!(
        doc.select(&Selector::parse("html[lang='en'][dir='ltr']").unwrap())
            .next()
            .is_some(),
        "English must render ltr after explicitly saving locale=en"
    );
    assert!(
        selected(&doc, "theme", "dark"),
        "dark must be selected after save"
    );
    assert!(
        !selected(&doc, "theme", "system"),
        "stale selection must not persist"
    );

    // Locale round-trip drives direction: fa renders RTL, and stays across the next read.
    let switched = browser
        .request(
            &app,
            Method::POST,
            SETTINGS,
            false,
            reread.form(SETTINGS, &[("locale", "fa"), ("theme", "dark")]),
        )
        .await;
    assert_eq!(switched.status, StatusCode::OK, "locale save");
    let rtl = browser
        .request(&app, Method::GET, SETTINGS, false, String::new())
        .await;
    let doc = Html::parse_document(&rtl.html);
    assert!(
        doc.select(&Selector::parse("html[lang='fa'][dir='rtl']").unwrap())
            .next()
            .is_some()
    );
    assert!(selected(&doc, "locale", "fa"));
    assert!(
        selected(&doc, "theme", "dark"),
        "unmodified theme survives locale change"
    );

    // Invalid locale is refused non-2xx with an announced, linked error and nothing saved:
    // the previously stored pair must still be exactly what the last good save left.
    let refused = browser
        .request(
            &app,
            Method::POST,
            SETTINGS,
            true,
            rtl.form(SETTINGS, &[("locale", "kl"), ("theme", "light")]),
        )
        .await;
    assert!(
        refused.status.is_client_error(),
        "invalid locale must be refused"
    );
    let doc = Html::parse_document(&refused.html);
    assert!(
        doc.select(&Selector::parse("[role=alert][data-error='invalid-preference']").unwrap())
            .next()
            .is_some(),
        "invalid submission announces which control failed"
    );
    let after = browser
        .request(&app, Method::GET, SETTINGS, false, String::new())
        .await;
    let doc = Html::parse_document(&after.html);
    assert!(
        selected(&doc, "theme", "dark"),
        "failed submission changed nothing"
    );

    // Progressive equivalence: the HX fragment is markup-only and equally guarded.
    let fragment = browser
        .request(&app, Method::GET, SETTINGS, true, String::new())
        .await;
    assert_eq!(fragment.status, StatusCode::OK);
    sensitive(&fragment);
    assert!(
        !fragment
            .html
            .to_ascii_lowercase()
            .contains("<!doctype html>")
    );

    // The anonymous visitor gets no settings page and no stale cache of one.
    let mut ghost = Browser::default();
    let anonymous = ghost
        .request(&app, Method::GET, SETTINGS, false, String::new())
        .await;
    assert_eq!(
        anonymous.status,
        StatusCode::SEE_OTHER,
        "anonymous is redirected to sign-in"
    );
    let _ = SITE;
    let _ = TrustedNetwork(std::net::IpAddr::from([127, 0, 0, 1]));
}

#[tokio::test]
async fn phone_change_requires_two_captured_proofs() {
    let fx = fixture();
    let app = fx.web.router();
    let mut browser = signed_in(&fx).await;

    let page = browser
        .request(&app, Method::GET, PHONE_PAGE, false, String::new())
        .await;
    assert_eq!(page.status, StatusCode::OK, "phone page must render");
    sensitive(&page);
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse(&format!("form[action='{SEND_OLD}']")).unwrap())
            .next()
            .is_some()
    );
    assert!(
        doc.select(&Selector::parse(&format!("form[action='{SEND_NEW}']")).unwrap())
            .next()
            .is_some()
    );

    // Both purposes issue real OTPs; the numbers typed are the ACTUAL captured codes.
    let old_sent = browser
        .request(
            &app,
            Method::POST,
            SEND_OLD,
            false,
            page.form(SEND_OLD, &[("phone", PHONE)]),
        )
        .await;
    assert!(old_sent.status.is_success(), "old-number dispatch accepted");
    let old_code = fx.latest_code();
    let new_sent = browser
        .request(
            &app,
            Method::POST,
            SEND_NEW,
            false,
            old_sent.form(SEND_NEW, &[("phone", "09120009999")]),
        )
        .await;
    assert!(new_sent.status.is_success(), "new-number dispatch accepted");
    let new_code = fx.latest_code();
    assert_ne!(old_code, new_code, "each purpose carries its own code");

    // A wrong old code is refused with the announced error and changes nothing.
    let wrong = browser
        .request(
            &app,
            Method::POST,
            CONFIRM,
            false,
            new_sent.form(CONFIRM, &[("old_code", "000000"), ("new_code", &new_code)]),
        )
        .await;
    assert!(wrong.status.is_client_error(), "wrong proof refused");
    let doc = Html::parse_document(&wrong.html);
    assert!(
        doc.select(&Selector::parse("[role=alert][data-error='invalid-code']").unwrap())
            .next()
            .is_some()
    );

    // Both correct proofs complete the rebind on the SAME signed-in account.
    let done = browser
        .request(
            &app,
            Method::POST,
            CONFIRM,
            false,
            wrong.form(CONFIRM, &[("old_code", &old_code), ("new_code", &new_code)]),
        )
        .await;
    assert!(done.status.is_success(), "committed rebind");
    let doc = Html::parse_document(&done.html);
    assert!(
        doc.select(&Selector::parse("[data-change='completed']").unwrap())
            .next()
            .is_some()
    );
    let account = browser
        .request(&app, Method::GET, "/account", false, String::new())
        .await;
    assert_eq!(
        account.status,
        StatusCode::OK,
        "same session keeps working after change"
    );
}

#[tokio::test]
async fn staff_approval_never_from_end_user_channel() {
    let fx = fixture();
    let app = fx.web.router();
    let mut browser = signed_in(&fx).await;

    // The end-user support page is a direction only: it carries no approval control.
    let page = browser
        .request(&app, Method::GET, SUPPORT, false, String::new())
        .await;
    assert_eq!(page.status, StatusCode::OK, "support direction must render");
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse("[data-support-direction]").unwrap())
            .next()
            .is_some()
    );
    assert!(
        doc.select(&Selector::parse(&format!("form[action='{APPROVE}']")).unwrap())
            .next()
            .is_none(),
        "end-user page must not offer approval"
    );
    assert!(
        doc.select(&Selector::parse("input[name='actor']").unwrap())
            .next()
            .is_none(),
        "no client-supplied actor field in end-user markup"
    );

    // Posting an approval with only the end-user cookie is never authorized, with or
    // without plausible fields, full-page or HX, right origin or wrong origin.
    let signed = browser
        .request(&app, Method::GET, SIGN_IN, false, String::new())
        .await;
    let csrf = signed.form(
        SEND,
        &[
            ("phone", PHONE),
            ("actor", "019a53a0-0000-7000-8000-000000000099"),
        ],
    );
    let posted = browser
        .request(&app, Method::POST, APPROVE, false, csrf)
        .await;
    assert!(!posted.status.is_success(), "user cookie never approves");
    let forged = browser
        .request_with(
            &app,
            Method::POST,
            APPROVE,
            true,
            String::from("case=1"),
            |request| {
                request
                    .headers_mut()
                    .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
            },
        )
        .await;
    assert!(!forged.status.is_success(), "wrong origin never approves");
    let got = browser
        .request(&app, Method::GET, APPROVE, false, String::new())
        .await;
    assert!(got.status.is_client_error(), "GET cannot approve");
}

#[tokio::test]
async fn lost_number_direction_without_self_override() {
    let fx = fixture();
    let app = fx.web.router();
    let mut browser = signed_in(&fx).await;

    let page = browser
        .request(&app, Method::GET, SUPPORT, false, String::new())
        .await;
    assert_eq!(
        page.status,
        StatusCode::OK,
        "direction page must exist for the signed-in user"
    );
    sensitive(&page);
    let doc = Html::parse_document(&page.html);
    assert!(
        doc.select(&Selector::parse("[data-support-direction]").unwrap())
            .next()
            .is_some()
    );
    // No self-service override: the direction page cannot feed the change confirm step.
    assert!(
        doc.select(&Selector::parse(&format!("form[action='{CONFIRM}']")).unwrap())
            .next()
            .is_none(),
        "support direction cannot self-confirm a rebind without proofs"
    );
    assert!(
        doc.select(&Selector::parse("input[name='approval']").unwrap())
            .next()
            .is_none(),
        "no client-held approval token in end-user markup"
    );
}
