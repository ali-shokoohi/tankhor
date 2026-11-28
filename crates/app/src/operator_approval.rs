//! Offline validation of original operator intent. Has no storage or apply capability.
use ring::signature;
use rustls::pki_types::{SubjectPublicKeyInfoDer, pem::PemObject};
use serde::Deserialize;
use std::{
    env,
    fs::File,
    io::Read,
    path::Path,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u64,
    operator: String,
    scope: String,
    approval_id: String,
    generation: String,
    database_instance: String,
    target: String,
    identity_binding: String,
    issued_at: u64,
    expires_at: u64,
}

fn bytes(path: &Path, limit: usize) -> Option<Vec<u8>> {
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= limit).then_some(data)
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value != "00000000-0000-0000-0000-000000000000"
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

fn validate(args: impl Iterator<Item = String>) -> Option<()> {
    let (mut manifest, mut sig, mut target) = (None, None, None);
    let mut args = args;
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--manifest" => &mut manifest,
            "--signature" => &mut sig,
            "--target-id" => &mut target,
            _ => return None,
        };
        if slot.replace(args.next()?).is_some() {
            return None;
        }
    }
    let config = |name| env::var(name).ok();
    if bytes(Path::new(&config("TANKHOR_RESTORE_GATE")?), 7)? != b"closed\n" {
        return None;
    }
    let raw = bytes(Path::new(&manifest?), 16384)?;
    let sig = bytes(Path::new(&sig?), 64)?;
    let key = SubjectPublicKeyInfoDer::from_pem_slice(&bytes(
        Path::new(&config("TANKHOR_RESTORE_APPROVAL_KEY")?),
        4096,
    )?)
    .ok()?;
    let ed_key = key
        .as_ref()
        .strip_prefix(b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, ed_key)
        .verify(&raw, &sig)
        .ok()?;
    let m: Manifest = serde_json::from_slice(&raw).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    (m.version == 1
        && m.scope == "fresh-factor-enrollment"
        && !m.operator.is_empty()
        && m.operator == config("TANKHOR_RESTORE_OPERATOR")?
        && [
            &m.approval_id,
            &m.target,
            &m.generation,
            &m.database_instance,
        ]
        .into_iter()
        .all(|s| uuid(s))
        && m.target == target?
        && m.target == config("TANKHOR_RESTORE_EXPECTED_TARGET")?
        && m.identity_binding.len() == 64
        && m.identity_binding
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && m.identity_binding == config("TANKHOR_RESTORE_EXPECTED_IDENTITY_BINDING")?
        && m.generation == config("TANKHOR_RESTORE_GENERATION")?
        && m.database_instance == config("TANKHOR_RESTORE_DATABASE_INSTANCE")?
        && m.issued_at <= now
        && now < m.expires_at)
        .then_some(())
}

pub(super) fn run(args: impl Iterator<Item = String>) -> ExitCode {
    if validate(args).is_some() {
        println!("operator approval validated");
        ExitCode::SUCCESS
    } else {
        eprintln!("restore approval refused");
        ExitCode::FAILURE
    }
}
