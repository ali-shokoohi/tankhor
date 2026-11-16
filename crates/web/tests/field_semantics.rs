use askama::Template;
use kernel::locale::{Locale, Theme};
use scraper::{Html, Selector};
use web::i18n::ConsoleCatalog;
use web::shell::{FieldViewModel, ShellPreferences, ShellView};

#[test]
fn field_errors_are_labeled_linked_and_non_colour_only() {
    let catalog = ConsoleCatalog::load_authoritative().unwrap();
    for locale in [Locale::Fa, Locale::En] {
        let error = catalog.format(locale, "validation-required", &[]).unwrap();
        let field = FieldViewModel {
            id: "setting-value".to_owned(),
            name: "value".to_owned(),
            label: catalog.format(locale, "setting-value-label", &[]).unwrap(),
            value: "not-a-number".to_owned(),
            error: Some(error.clone()),
            required: true,
        };
        let view = ShellView::foundation(
            &catalog,
            ShellPreferences::new(locale, Theme::System),
            "csrf-test-token",
            Some(field),
        )
        .unwrap();
        let document = Html::parse_document(&view.render().unwrap());
        let input = document
            .select(&Selector::parse("input#setting-value").unwrap())
            .next()
            .expect("rendered field control");

        let label = document
            .select(&Selector::parse("label[for=\"setting-value\"]").unwrap())
            .next()
            .expect("explicit field label");
        assert!(!label.text().collect::<String>().trim().is_empty());
        assert_eq!(input.value().attr("name"), Some("value"));
        assert_eq!(input.value().attr("value"), Some("not-a-number"));
        assert!(input.value().attr("required").is_some());
        assert_eq!(input.value().attr("aria-invalid"), Some("true"));

        for attribute in ["aria-describedby", "aria-errormessage"] {
            let error_id = input
                .value()
                .attr(attribute)
                .unwrap_or_else(|| panic!("{locale:?}: missing {attribute}"));
            assert_eq!(error_id, "setting-value-error");
            let message = document
                .select(&Selector::parse(&format!("#{error_id}")).unwrap())
                .next()
                .expect("linked error element");
            assert_eq!(message.text().collect::<String>().trim(), error);
            assert_eq!(message.value().attr("role"), Some("alert"));
        }
    }
}
