//! T036: executable composition over disposable, restricted resources.

mod support {
    pub mod network_sandbox;
}

use std::process::Command;

const HARNESS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/support/identity_composition.py"
);

#[test]
fn coherent_fake_serves_identity_without_external_services() {
    let sandbox = support::network_sandbox::OutboundNetworkSandbox::prepare_verified()
        .expect("verify isolated loopback before launching the fake app");
    let status = sandbox
        .command("python3", &[HARNESS, env!("CARGO_BIN_EXE_app"), "fake"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test]
async fn coherent_real_serves_identity_with_distinct_keys_and_both_user_templates() {
    let database = testkit::fixtures::database::ProvisionedDatabaseUrls::create_from_env(&format!(
        "identity_composition_{}",
        std::process::id()
    ))
    .await
    .expect("create a disposable composition database");
    let config = app::config::AppConfig::from_pairs([
        ("TANKHOR_ENV", "development"),
        ("TANKHOR_ADAPTERS", "real"),
    ])
    .unwrap();
    app::migrate::run_migrate(&config, Some(database.migration_url()))
        .await
        .expect("migrate the disposable database");
    let status = Command::new("python3")
        .args([HARNESS, env!("CARGO_BIN_EXE_app"), "real"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("DATABASE_URL", database.runtime_url())
        .status()
        .unwrap();
    drop(database);
    assert!(status.success());
}

#[test]
fn production_refuses_fake_before_listening() {
    let output = Command::new(env!("CARGO_BIN_EXE_app"))
        .arg("serve")
        .env_clear()
        .env("TANKHOR_ENV", "production")
        .env("TANKHOR_ADAPTERS", "fake")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("TANKHOR_ADAPTERS=fake is forbidden"));
}
