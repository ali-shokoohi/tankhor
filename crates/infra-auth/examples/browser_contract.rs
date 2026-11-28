//! Isolated browser-test peer. Public options/responses only cross its private pipes.
use admin::domain::secrets::SecretBytes;
use infra_auth::passkey::PasskeyEngine;
use serde_json::Value;
use std::io::{self, BufRead, Write};

fn read_line(input: &mut impl BufRead) -> SecretBytes {
    let mut line = String::new();
    assert!(
        input.read_line(&mut line).unwrap() > 0,
        "browser fixture closed"
    );
    SecretBytes::new(line.into_bytes())
}

fn send(public: &SecretBytes) {
    println!("{}", std::str::from_utf8(public.expose()).unwrap());
    io::stdout().flush().unwrap();
}

fn main() {
    let origin = std::env::args().nth(1).expect("local fixture origin");
    let engine = PasskeyEngine::new("localhost", &origin).unwrap();
    let mut input = io::stdin().lock();
    let (public, state) = engine
        .begin_registration(uuid::Uuid::from_u128(1), "fixture")
        .unwrap();
    send(&public);
    let credential = engine
        .finish_registration(&state, &read_line(&mut input))
        .expect("registration refused");
    let (public, state) = engine
        .begin_authentication(std::slice::from_ref(&credential.credential))
        .unwrap();
    send(&public);
    let verified = engine
        .finish_authentication(&state, &read_line(&mut input), &credential.credential)
        .expect("assertion refused");
    assert_eq!(verified.credential_id, credential.credential_id);
    println!("{}", Value::Bool(true));
}
