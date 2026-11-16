mod support;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use scraper::{Html, Selector};
use support::{
    CSRF, Fixture, ORIGIN,
    screens::{SCREENS, Screen, render_screen_with},
};
use tower::ServiceExt;
use web::{
    console::preferences::preferences_router,
    security::{CookieKind, CookieSecurityPolicy, CsrfContext},
};

async fn stored_cookie(screen: Screen, lang: &str, theme: &str) -> String {
    let fixture = Fixture::new();
    let response = preferences_router(fixture.csrf(), screen.policy())
        .oneshot(
            Request::post("/console/preferences")
                .header(header::ORIGIN, ORIGIN)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .extension(CsrfContext::new(CSRF))
                .body(Body::from(format!(
                    "csrf_token={CSRF}&lang={lang}&theme={theme}&return_to=/console/admins"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    set_cookie.split(';').next().unwrap().to_owned()
}

fn presentation(html: &str) -> (String, String, String) {
    let document = Html::parse_document(html);
    let root = document
        .select(&Selector::parse("html").unwrap())
        .next()
        .unwrap();
    let attr = |name: &str| root.value().attr(name).unwrap_or("<absent>").to_owned();
    (attr("lang"), attr("dir"), attr("data-theme"))
}

fn expected(lang: &str, theme: &str) -> (String, String, String) {
    let dir = if lang == "fa" { "rtl" } else { "ltr" };
    (lang.to_owned(), dir.to_owned(), theme.to_owned())
}

#[tokio::test]
async fn stored_preference_survives_navigation_to_other_console_pages() {
    for (lang, theme) in [
        ("fa", "dark"),
        ("en", "dark"),
        ("fa", "light"),
        ("en", "light"),
        ("fa", "system"),
        ("en", "system"),
    ] {
        for screen in SCREENS {
            let cookie = stored_cookie(screen, lang, theme).await;
            let html = render_screen_with(screen, None, Some(&cookie)).await;
            assert_eq!(
                presentation(&html),
                expected(lang, theme),
                "{} ignored stored preference {lang}/{theme}",
                screen.name()
            );
        }
    }
}

#[tokio::test]
async fn explicit_query_overrides_stored_preference_and_invalid_query_falls_back_to_it() {
    for screen in SCREENS {
        let cookie = stored_cookie(screen, "fa", "dark").await;
        let html = render_screen_with(screen, Some(("en", "light")), Some(&cookie)).await;
        assert_eq!(
            presentation(&html),
            expected("en", "light"),
            "{} did not honour explicit selection",
            screen.name()
        );
        let html = render_screen_with(screen, Some(("de", "sepia")), Some(&cookie)).await;
        assert_eq!(
            presentation(&html),
            expected("fa", "dark"),
            "{} did not fall back to the stored preference",
            screen.name()
        );
    }
}

#[tokio::test]
async fn malformed_or_unsupported_preference_cookies_fall_back_to_documented_defaults() {
    for screen in SCREENS {
        let name = CookieKind::Preference.cookie_name(screen.policy());
        for value in [
            "fa",
            "fa-sepia",
            "de-dark",
            "fa-dark-extra",
            "",
            "FA-DARK",
            "-dark",
            "fa-",
            "fa_dark",
            "%00-%00",
        ] {
            let cookie = format!("{name}={value}");
            let html = render_screen_with(screen, None, Some(&cookie)).await;
            assert_eq!(
                presentation(&html),
                expected("fa", "system"),
                "{} accepted malformed preference cookie {value:?}",
                screen.name()
            );
        }
    }
}

#[tokio::test]
async fn preference_cookie_from_another_policy_is_ignored() {
    let screen = Screen::Admins;
    let other = if screen.policy() == CookieSecurityPolicy::production() {
        CookieSecurityPolicy::loopback_insecure_dev()
    } else {
        CookieSecurityPolicy::production()
    };
    let cookie = format!("{}=en-dark", CookieKind::Preference.cookie_name(other));
    let html = render_screen_with(screen, None, Some(&cookie)).await;
    assert_eq!(presentation(&html), expected("fa", "system"));
}
