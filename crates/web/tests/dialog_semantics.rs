use askama::Template;
use scraper::{Html, Selector};

#[derive(Template)]
#[template(path = "partials/dialog.html")]
struct DialogFixture<'a> {
    id: &'a str,
    title: &'a str,
    description: &'a str,
    close_label: &'a str,
    confirm_label: &'a str,
    return_focus_id: &'a str,
}

#[test]
fn dialog_has_named_controls_and_focus_return_metadata() {
    let rendered = DialogFixture {
        id: "publication-confirmation",
        title: "Confirm publication",
        description: "Review the approved revision before publishing.",
        close_label: "Cancel and return",
        confirm_label: "Publish now",
        return_focus_id: "publish-change",
    }
    .render()
    .unwrap();
    let document = Html::parse_document(&rendered);
    let dialog = document
        .select(&Selector::parse("dialog#publication-confirmation").unwrap())
        .next()
        .expect("native dialog");

    for (attribute, selector, expected_text) in [
        ("aria-labelledby", "h2", "Confirm publication"),
        (
            "aria-describedby",
            "p",
            "Review the approved revision before publishing.",
        ),
    ] {
        let id = dialog
            .value()
            .attr(attribute)
            .unwrap_or_else(|| panic!("missing {attribute}"));
        let element = document
            .select(&Selector::parse(&format!("#{id}")).unwrap())
            .next()
            .expect("dialog naming element");
        assert_eq!(element.value().name(), selector);
        assert_eq!(element.text().collect::<String>().trim(), expected_text);
    }
    assert_eq!(dialog.value().attr("tabindex"), Some("-1"));
    assert_eq!(
        dialog.value().attr("data-return-focus"),
        Some("publish-change")
    );

    let close = dialog
        .select(&Selector::parse("form[method=\"dialog\"] button").unwrap())
        .next()
        .expect("native close action");
    assert_eq!(close.value().attr("type"), Some("submit"));
    assert_eq!(close.value().attr("value"), Some("cancel"));
    assert_eq!(close.text().collect::<String>().trim(), "Cancel and return");
    assert!(close.value().attr("autofocus").is_some());
    assert!(
        document
            .select(&Selector::parse("script").unwrap())
            .next()
            .is_none()
    );
}
