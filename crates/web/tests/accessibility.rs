mod support;

use std::collections::HashSet;

use scraper::{ElementRef, Html, Selector};
use support::screens::{SCREENS, render_screen};

fn has_explicit_or_wrapping_label(control: &ElementRef, document: &Html) -> bool {
    if control.value().attr("aria-label").is_some()
        || control.value().attr("aria-labelledby").is_some()
        || control
            .ancestors()
            .filter_map(ElementRef::wrap)
            .any(|ancestor| ancestor.value().name() == "label")
    {
        return true;
    }
    control.value().attr("id").is_some_and(|id| {
        document
            .select(&Selector::parse(&format!("label[for=\"{id}\"]")).unwrap())
            .next()
            .is_some()
    })
}

#[tokio::test]
async fn foundation_tasks_are_keyboard_and_assistive_accessible() {
    for screen in SCREENS {
        for lang in ["fa", "en"] {
            let rendered = render_screen(screen, lang, "system").await;
            let document = Html::parse_document(&rendered);
            let context = format!("{}/{lang}", screen.name());
            assert_eq!(
                document.select(&Selector::parse("h1").unwrap()).count(),
                1,
                "{context}: one page heading"
            );
            assert!(
                document
                    .select(&Selector::parse("main#main-content[tabindex=\"-1\"]").unwrap())
                    .next()
                    .is_some(),
                "{context}: focusable main landmark"
            );
            assert!(
                document
                    .select(&Selector::parse("a[href=\"#main-content\"]").unwrap())
                    .next()
                    .is_some(),
                "{context}: skip link"
            );

            let mut ids = HashSet::new();
            for element in document.select(&Selector::parse("[id]").unwrap()) {
                assert!(
                    ids.insert(element.value().id().unwrap()),
                    "{context}: duplicate id"
                );
            }
            for element in document.select(&Selector::parse("[tabindex]").unwrap()) {
                let tabindex = element
                    .value()
                    .attr("tabindex")
                    .unwrap()
                    .parse::<i32>()
                    .unwrap();
                assert!(
                    tabindex <= 0,
                    "{context}: positive tabindex disrupts reading order"
                );
            }
            for control in
                document.select(&Selector::parse("input, select, textarea, button").unwrap())
            {
                if control.value().name() == "input"
                    && control.value().attr("type") == Some("hidden")
                {
                    continue;
                }
                let text = control.text().collect::<String>();
                assert!(
                    !text.trim().is_empty() || has_explicit_or_wrapping_label(&control, &document),
                    "{context}: unnamed {} control",
                    control.value().name()
                );
            }
            for link in document.select(&Selector::parse("a").unwrap()) {
                assert!(
                    !link.text().collect::<String>().trim().is_empty()
                        || link.value().attr("aria-label").is_some(),
                    "{context}: unnamed link"
                );
            }
            for image in document.select(&Selector::parse("img").unwrap()) {
                assert!(
                    !image
                        .value()
                        .attr("alt")
                        .unwrap_or_default()
                        .trim()
                        .is_empty(),
                    "{context}: image without meaningful alternative"
                );
            }
        }
    }
}
