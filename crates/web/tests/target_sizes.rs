use web::shell::CONSOLE_STYLESHEET;

fn rule_body(selector: &str) -> &str {
    let start = CONSOLE_STYLESHEET
        .find(&format!("{selector} {{"))
        .unwrap_or_else(|| panic!("missing CSS rule for {selector}"));
    let body = &CONSOLE_STYLESHEET[start..];
    body.split_once('{')
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(body, _)| body)
        .expect("complete CSS rule")
}

#[test]
fn controls_have_44px_targets_and_visible_token_focus() {
    let controls = ":is(a, button, input, select, textarea, summary, [role=\"button\"])";
    let target_rule = rule_body(controls);
    assert!(target_rule.contains("min-block-size: var(--tk-target-touch-min)"));
    assert!(target_rule.contains("min-inline-size: var(--tk-target-touch-min)"));

    let focus_selector = format!("{controls}:focus-visible");
    let focus_rule = rule_body(&focus_selector);
    assert!(focus_rule.contains("outline: 2px solid var(--tk-color-border-control)"));
    assert!(focus_rule.contains("outline-offset: 2px"));
    assert!(!focus_rule.contains("outline: none"));
    assert!(!focus_rule.contains("--tk-color-border)"));

    for selector in [".tk-control", ".tk-nav-link", ".tk-button"] {
        assert!(rule_body(selector).contains("var(--tk-target-"));
    }
}
