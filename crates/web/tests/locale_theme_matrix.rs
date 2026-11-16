//! T443: every foundation screen supports the locale/theme and bidi contract.

mod support;

use scraper::{Html, Selector};
use support::screens::{SCREENS, Screen, render_screen};

fn selector(value: &str) -> Selector {
    Selector::parse(value).unwrap()
}

fn text(element: scraper::ElementRef<'_>) -> String {
    element.text().collect::<String>().trim().to_owned()
}

fn assert_localized_labels(document: &Html, screen: Screen, theme: &str) {
    const ENGLISH_ONLY: [&str; 18] = [
        "Version",
        "Subject",
        "Credential",
        "Revision",
        "ID",
        "Reason",
        "Metadata",
        "Preview ID",
        "Effect rule",
        "Publication",
        "Scheduler",
        "Approver",
        "Executed by",
        "Scheduled",
        "Actual",
        "Change",
        "Approval",
        "scheduled_at",
    ];
    for label in document.select(&selector("dt, th, label")) {
        let label = text(label);
        assert!(
            !ENGLISH_ONLY.contains(&label.as_str()),
            "{} has untranslated label {label:?} for fa/{theme}",
            screen.name()
        );
    }
}

#[tokio::test]
async fn foundation_screens_support_both_languages_and_all_themes() {
    for screen in SCREENS {
        for lang in ["fa", "en"] {
            for theme in ["light", "dark", "system"] {
                let body = render_screen(screen, lang, theme).await;
                let document = Html::parse_document(&body);
                let html = document
                    .select(&selector("html"))
                    .next()
                    .unwrap_or_else(|| panic!("{} lacks html for {lang}/{theme}", screen.name()));
                assert_eq!(
                    html.value().attr("lang"),
                    Some(lang),
                    "{} lang for {lang}/{theme}",
                    screen.name()
                );
                assert_eq!(
                    html.value().attr("dir"),
                    Some(if lang == "fa" { "rtl" } else { "ltr" }),
                    "{} direction for {lang}/{theme}",
                    screen.name()
                );
                assert_eq!(
                    html.value().attr("data-theme"),
                    Some(theme),
                    "{} theme for {lang}/{theme}",
                    screen.name()
                );
                assert_eq!(
                    document.select(&selector("h1")).count(),
                    1,
                    "{} must have one h1 for {lang}/{theme}",
                    screen.name()
                );
                assert!(
                    document.select(&selector("main#main-content")).count() == 1,
                    "{} lacks its main landmark for {lang}/{theme}",
                    screen.name()
                );
                assert!(
                    document
                        .select(&selector("a[href='#main-content']"))
                        .count()
                        == 1,
                    "{} lacks a skip link for {lang}/{theme}",
                    screen.name()
                );
                for href in ["/static/tokens.css", "/static/console.css"] {
                    assert!(
                        document
                            .select(&selector(&format!("link[href='{href}']")))
                            .count()
                            == 1,
                        "{} lacks {href} for {lang}/{theme}",
                        screen.name()
                    );
                }
                if lang == "fa" {
                    assert_localized_labels(&document, screen, theme);
                }
            }
        }
    }
}

#[tokio::test]
async fn persian_direction_and_digits_preserve_identifiers() {
    for screen in SCREENS {
        let body = render_screen(screen, "fa", "dark").await;
        let document = Html::parse_document(&body);
        for code in document.select(&selector("code")) {
            let value = text(code);
            if value.bytes().any(|byte| byte.is_ascii_digit()) {
                assert_eq!(
                    code.value().attr("dir"),
                    Some("ltr"),
                    "{} does not isolate identifier {value:?}",
                    screen.name()
                );
            }
            assert!(
                !value.contains(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']),
                "{} localizes an identifier: {value:?}",
                screen.name()
            );
        }
        for time in document.select(&selector("time")) {
            assert_eq!(
                time.value().attr("dir"),
                Some("ltr"),
                "{} does not isolate its timestamp",
                screen.name()
            );
            assert!(!text(time).contains(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']));
        }
    }

    let settings = Html::parse_document(&render_screen(Screen::SettingsList, "fa", "light").await);
    let bounds = settings
        .select(&selector(".tk-setting-bounds"))
        .next()
        .expect("seeded setting bounds");
    let bounds = text(bounds);
    assert!(bounds.contains(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']));
    assert!(!bounds.bytes().any(|byte| byte.is_ascii_digit()));

    let change = Html::parse_document(&render_screen(Screen::Change, "fa", "system").await);
    for value in change.select(&selector(".change-meta dd strong")) {
        let value = text(value);
        assert!(value.contains(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']));
        assert!(!value.bytes().any(|byte| byte.is_ascii_digit()));
    }

    let settings = Html::parse_document(&render_screen(Screen::SettingsList, "en", "light").await);
    let bounds = text(
        settings
            .select(&selector(".tk-setting-bounds"))
            .next()
            .expect("seeded setting bounds"),
    );
    assert!(bounds.bytes().any(|byte| byte.is_ascii_digit()));
    assert!(!bounds.contains(['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹']));

    let styles = web::shell::CONSOLE_STYLESHEET;
    assert!(
        !styles.contains("scaleX(-1)"),
        "the brand must never be mirrored"
    );
}
