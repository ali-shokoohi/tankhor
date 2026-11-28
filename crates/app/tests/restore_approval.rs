//! Operator CLI boundary: a valid signature for A cannot authorize B.
use std::process::Command;

#[test]
fn signed_restore_approval_for_a_is_refused_for_b_before_database_access() {
    let result = Command::new("python3")
        .arg("-c")
        .arg(include_str!("support/restore_approval.py"))
        .arg(env!("CARGO_BIN_EXE_app"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
