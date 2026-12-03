//! T077: received-code phone-change and reviewed-support journeys driven over HTTP
//! against the composed real-mode app with loopback provider receivers.

use std::process::Command;

const HARNESS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/support/identity_phone_http.py"
);

async fn drive(journey: &str) {
    let database = testkit::fixtures::database::ProvisionedDatabaseUrls::create_from_env(&format!(
        "identity_phone_http_{}_{}",
        journey.to_lowercase(),
        std::process::id()
    ))
    .await
    .expect("create a disposable phone-change journey database");
    let config = app::config::AppConfig::from_pairs([
        ("TANKHOR_ENV", "development"),
        ("TANKHOR_ADAPTERS", "real"),
    ])
    .unwrap();
    app::migrate::run_migrate(&config, Some(database.migration_url()))
        .await
        .expect("migrate the disposable database");
    let status = Command::new("python3")
        .args([HARNESS, env!("CARGO_BIN_EXE_app"), "real", journey])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("DATABASE_URL", database.runtime_url())
        .status()
        .unwrap();
    drop(database);
    assert!(status.success(), "journey {journey} failed");
}

#[tokio::test]
async fn received_change_otps_rebind_same_account() {
    drive("A").await;
}

#[tokio::test]
async fn received_replacement_otp_through_review_to_committed_rebind() {
    drive("B").await;
}
