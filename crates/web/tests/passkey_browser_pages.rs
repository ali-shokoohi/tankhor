//! Render the two delivered begin pages for the isolated browser bridge contract.
mod support;

use support::screens::{Screen, render_screen};

#[tokio::test]
async fn render_passkey_browser_pages() {
    for (screen, name, action) in [
        (
            Screen::EnrollmentPasskey,
            "registration",
            "/console/enrol/passkey/finish",
        ),
        (
            Screen::PasskeySignIn,
            "authentication",
            "/console/sign-in/passkey/finish",
        ),
    ] {
        let html = render_screen(screen, "en", "light").await;
        assert!(html.contains(&format!("action=\"{action}\"")));
        assert!(html.contains("src=\"/console/static/passkey.js\""));
        if let Some(dir) = std::env::var_os("TANKHOR_BRIDGE_TEST_PAGES") {
            std::fs::write(std::path::Path::new(&dir).join(name), html).unwrap();
        }
    }
}
