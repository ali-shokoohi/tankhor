use web::preferences::CarriedFormState;

fn state(body: &str) -> CarriedFormState {
    CarriedFormState::from_form_body(body.as_bytes())
}

#[test]
fn preference_changes_preserve_safe_form_state_only() {
    let carried = state(
        "csrf_token=tok&lang=en&theme=dark&change=019a53a0-0000-7000-8000-000000000001\
         &expected_head=019a53a0-0000-7000-8000-000000000002&revision=3\
         &value=+25+&formats=jpeg&formats=webp&local_date=2026-11-20&local_time=09%3A30\
         &time_zone=Asia%2FTehran&viewport=mobile",
    );

    assert_eq!(carried.get("value"), Some(" 25 "));
    assert_eq!(carried.all("formats"), vec!["jpeg", "webp"]);
    assert_eq!(
        carried.get("change"),
        Some("019a53a0-0000-7000-8000-000000000001")
    );
    assert_eq!(
        carried.get("expected_head"),
        Some("019a53a0-0000-7000-8000-000000000002")
    );
    assert_eq!(carried.get("revision"), Some("3"));
    assert_eq!(carried.get("local_date"), Some("2026-11-20"));
    assert_eq!(carried.get("local_time"), Some("09:30"));
    assert_eq!(carried.get("time_zone"), Some("Asia/Tehran"));
    assert_eq!(carried.get("viewport"), Some("mobile"));
}

#[test]
fn carried_state_keeps_invalid_but_safe_input_and_empty_versus_absent() {
    let carried = state("value=not-a-number&local_time=&zone=Mars%2FOlympus");

    assert_eq!(carried.get("value"), Some("not-a-number"));
    assert_eq!(carried.get("local_time"), Some(""));
    assert_eq!(carried.get("zone"), Some("Mars/Olympus"));
    assert_eq!(carried.get("local_date"), None);
    assert!(carried.all("formats").is_empty());
}

#[test]
fn carried_state_never_contains_secrets_credentials_or_unknown_fields() {
    let canaries = [
        "code=123456",
        "otp=654321",
        "totp_secret=JBSWY3DPEHPK3PXP",
        "secret=SHARED-SECRET-CANARY",
        "provisioning_qr=data%3Aimage%2Fpng%3Bbase64%2CCANARY",
        "credential=ASSERTION-CANARY",
        "response=WEBAUTHN-RESPONSE-CANARY",
        "challenge=CHALLENGE-CANARY",
        "password=PASSWORD-CANARY",
        "private_key=KEY-CANARY",
        "session=SESSION-CANARY",
        "browser=BROWSER-CANARY",
        "csrf_token=CSRF-CANARY",
        "phone=%2B989120000000",
        "unknown_field=UNKNOWN-CANARY",
    ];
    let body = format!("value=42&{}", canaries.join("&"));
    let carried = state(&body);

    assert_eq!(carried.get("value"), Some("42"));
    for (name, _) in canaries.iter().filter_map(|pair| pair.split_once('=')) {
        assert_eq!(carried.get(name), None, "{name} must never be carried");
    }
    let names: Vec<&str> = carried.fields().map(|(name, _)| name).collect();
    assert_eq!(names, vec!["value"]);
    for needle in [
        "CANARY",
        "123456",
        "654321",
        "JBSWY3DPEHPK3PXP",
        "989120000000",
    ] {
        assert!(
            !carried.fields().any(|(_, value)| value.contains(needle)),
            "{needle} leaked into carried values"
        );
    }
}

#[test]
fn carried_state_debug_output_never_prints_values() {
    let carried = state("value=PRIVATE-DRAFT-TEXT&revision=7&secret=SECRET-CANARY");
    let debug = format!("{carried:?}");

    assert!(!debug.contains("PRIVATE-DRAFT-TEXT"));
    assert!(!debug.contains("SECRET-CANARY"));
    assert!(!debug.contains('7'));
}

#[test]
fn carried_state_tolerates_malformed_bodies_without_panicking() {
    assert_eq!(state("").fields().count(), 0);
    assert_eq!(state("&&&=&value").get("value"), Some(""));
    assert_eq!(state("value=%ZZ%4").get("value"), Some("%ZZ%4"));
    assert_eq!(
        CarriedFormState::from_form_body(&[0xff, 0xfe, b'=', 0x80])
            .fields()
            .count(),
        0
    );
}

#[test]
fn carried_state_preserves_first_value_order_and_all_repeats() {
    let carried = state("formats=png&value=1&formats=jpeg&value=2&formats=avif");

    assert_eq!(carried.all("formats"), vec!["png", "jpeg", "avif"]);
    assert_eq!(carried.get("value"), Some("1"));
    assert_eq!(carried.all("value"), vec!["1", "2"]);
}
