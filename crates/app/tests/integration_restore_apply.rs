//! Private receiver contract: two independent attempts against one disposable database.
use std::process::Command;

#[tokio::test]
async fn duplicate_restore_consumption_commits_one_grant_and_one_audit_event() {
    let db = testkit::fixtures::database::ProvisionedDatabaseUrls::create_from_env(&format!(
        "restore_apply_{}",
        std::process::id()
    ))
    .await
    .unwrap();
    let config = app::config::AppConfig::from_pairs([
        ("TANKHOR_ENV", "development"),
        ("TANKHOR_ADAPTERS", "real"),
    ])
    .unwrap();
    app::migrate::run_migrate(&config, Some(db.migration_url()))
        .await
        .unwrap();
    let python =
        std::env::var_os("TANKHOR_TEST_OPERATOR_PYTHON").unwrap_or_else(|| "python3".into());
    let result = Command::new(python)
        .arg("-IB")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/restore_apply_pair.py"
        ))
        .arg(env!("CARGO_BIN_EXE_app"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("DATABASE_URL", db.runtime_url())
        .env("FIXTURE_MIGRATION_URL", db.migration_url())
        .status();
    db.drop_database().await.unwrap();
    assert!(
        result.unwrap().success(),
        "authenticated restore-apply pair did not complete"
    );
}
