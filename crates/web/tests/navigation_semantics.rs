use askama::Template;
use kernel::locale::{Locale, Theme};
use scraper::{Html, Selector};
use web::i18n::ConsoleCatalog;
use web::shell::{ShellPreferences, ShellView};

#[test]
fn console_navigation_has_one_h1_and_logical_reading_order() {
    let catalog = ConsoleCatalog::load_authoritative().unwrap();
    for locale in [Locale::Fa, Locale::En] {
        let rendered = ShellView::foundation(
            &catalog,
            ShellPreferences::new(locale, Theme::System),
            "csrf-test-token",
            None,
        )
        .unwrap()
        .render()
        .unwrap();
        let document = Html::parse_document(&rendered);
        let root = document
            .select(&Selector::parse("html").unwrap())
            .next()
            .unwrap();
        assert_eq!(root.value().attr("lang"), Some(locale.as_tag()));
        assert_eq!(root.value().attr("dir"), Some(locale.direction().as_str()));

        let headings = document
            .select(&Selector::parse("h1").unwrap())
            .collect::<Vec<_>>();
        assert_eq!(headings.len(), 1, "{locale:?}: duplicate page headings");
        assert!(
            document
                .select(&Selector::parse("main#main-content h1").unwrap())
                .next()
                .is_some()
        );
        assert_eq!(document.select(&Selector::parse("h2").unwrap()).count(), 0);

        let skip = document
            .select(&Selector::parse("body > a[href=\"#main-content\"]").unwrap())
            .next()
            .expect("skip link precedes navigation and content");
        assert!(!skip.text().collect::<String>().trim().is_empty());
        let navigation = document
            .select(&Selector::parse("header nav[aria-label]").unwrap())
            .next()
            .expect("named primary navigation");
        assert!(navigation.value().attr("aria-label").is_some());
        assert!(
            navigation
                .select(&Selector::parse("a[aria-current=\"page\"]").unwrap())
                .next()
                .is_some()
        );
        let brand = document
            .select(&Selector::parse(".tk-brand-mark").unwrap())
            .next()
            .expect("brand mark");
        assert_eq!(brand.value().attr("dir"), Some("ltr"));
        assert!(!brand.text().collect::<String>().trim().is_empty());

        let skip_position = rendered.find("tk-skip-link").unwrap();
        let navigation_position = rendered.find("<nav").unwrap();
        let main_position = rendered.find("<main").unwrap();
        let heading_position = rendered.find("<h1").unwrap();
        assert!(skip_position < navigation_position);
        assert!(navigation_position < main_position);
        assert!(main_position < heading_position);

        for image in document.select(&Selector::parse("img").unwrap()) {
            assert!(
                !image
                    .value()
                    .attr("alt")
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            );
        }
        assert_eq!(document.select(&Selector::parse("svg").unwrap()).count(), 0);
    }
}
