//! Isolated receiver; the CLI accepts no address or request-selected trust inputs.
use ring::{digest, signature};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, SubjectPublicKeyInfoDer, pem::PemObject},
    server::WebPkiClientVerifier,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::{
    fs,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, ()>;
const LIMIT: usize = 16384;
fn config(name: &str) -> Result<Vec<u8>> {
    let path = PathBuf::from(std::env::var_os(name).ok_or(())?);
    if !path.is_absolute() {
        return Err(());
    }
    let mut buf = Vec::new();
    fs::File::open(path)
        .map_err(|_| ())?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| ())?;
    if buf.len() > LIMIT {
        return Err(());
    }
    Ok(buf)
}

// Derive parses directly from the input stream. Duplicate decoded names are
// errors, even if both values match. No intermediate JSON map is constructed.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Statement {
    #[serde(rename = "statement_type")]
    kind: String,
    claim: String,
    issuer: String,
    key_id: String,
    approval_id: String,
    target_id: String,
    restore_generation: String,
    database_instance: String,
    registry_consumption_id: String,
    scope: String,
    identity_binding: String,
    journal_reservation_id: String,
    journal_version: String,
    issued_at: u64,
    expires_at: u64,
    approval_sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    issuer: String,
    key_id: String,
    approval_id: String,
    target_id: String,
    restore_generation: String,
    database_instance: String,
    registry_consumption_id: String,
    scope: String,
    identity_binding: String,
    journal_reservation_id: String,
    journal_version: String,
    journal_namespace: String,
}

fn uuid(s: &str) -> bool {
    s.len() == 36
        && s != "00000000-0000-0000-0000-000000000000"
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}
fn label(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn base64url(s: &str) -> bool {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let Some(last) = s
        .bytes()
        .last()
        .and_then(|b| ABC.iter().position(|&a| a == b))
    else {
        return false;
    };
    s.bytes().all(|b| ABC.contains(&b))
        && match s.len() % 4 {
            0 => true,
            2 => last % 16 == 0,
            3 => last % 4 == 0,
            _ => false,
        }
}
fn verify(payload: &[u8], sig: &[u8; 64]) -> Result<Statement> {
    let s: Statement = serde_json::from_slice(payload).map_err(|_| ())?;
    if serde_json_canonicalizer::to_vec(&s).map_err(|_| ())? != payload {
        return Err(());
    }
    let key = SubjectPublicKeyInfoDer::from_pem_slice(&config("TANKHOR_APPLY_SIGNER_KEY")?)
        .map_err(|_| ())?;
    // RFC 8410: exact Ed25519 AlgorithmIdentifier, absent parameters and a
    // 32-byte byte-aligned BIT STRING. Reject a key of any other algorithm.
    let raw = key
        .as_ref()
        .strip_prefix(b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00")
        .filter(|v| v.len() == 32)
        .ok_or(())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, raw)
        .verify(payload, sig)
        .map_err(|_| ())?;
    let e: Expected = serde_json::from_slice(&config("TANKHOR_APPLY_EXPECTED")?).map_err(|_| ())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ())?
        .as_secs();
    let d = digest::digest(&digest::SHA256, &config("TANKHOR_APPLY_APPROVAL")?);
    let mut hex = String::new();
    for b in d.as_ref() {
        write!(hex, "{b:02x}").map_err(|_| ())?;
    }
    if s.kind != "TankhorRestoreConsumption/v1"
        || s.claim != "worm-reservation-confirmed-then-registry-consumption-committed"
        || s.scope != "fresh-factor-enrollment"
        || e.journal_namespace.is_empty()
        || !label(&s.issuer)
        || !label(&s.key_id)
        || s.issued_at > now
        || now >= s.expires_at
        || s.expires_at > 9_007_199_254_740_991
        || s.approval_sha256 != hex
        || s.identity_binding.len() != 64
        || !s
            .identity_binding
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || ![
            &s.approval_id,
            &s.target_id,
            &s.restore_generation,
            &s.database_instance,
            &s.registry_consumption_id,
        ]
        .into_iter()
        .all(|v| uuid(v))
        || !base64url(&s.journal_reservation_id)
        || !base64url(&s.journal_version)
    {
        return Err(());
    }
    if [
        &s.issuer,
        &s.key_id,
        &s.approval_id,
        &s.target_id,
        &s.restore_generation,
        &s.database_instance,
        &s.registry_consumption_id,
        &s.scope,
        &s.identity_binding,
        &s.journal_reservation_id,
        &s.journal_version,
    ] != [
        &e.issuer,
        &e.key_id,
        &e.approval_id,
        &e.target_id,
        &e.restore_generation,
        &e.database_instance,
        &e.registry_consumption_id,
        &e.scope,
        &e.identity_binding,
        &e.journal_reservation_id,
        &e.journal_version,
    ] {
        return Err(());
    }
    Ok(s)
}
fn peer() -> Result<StreamOwned<ServerConnection, UnixStream>> {
    if config("TANKHOR_RESTORE_GATE")? != b"closed\n" {
        return Err(());
    }
    let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned().map_err(|_| ())?);
    socket.peer_addr().map_err(|_| ())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| ())?;
    socket
        .set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| ())?;
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(&config("TANKHOR_APPLY_TLS_CA")?).map_err(|_| ())?)
        .map_err(|_| ())?;
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .map_err(|_| ())?;
    let cert =
        CertificateDer::from_pem_slice(&config("TANKHOR_APPLY_TLS_CERT")?).map_err(|_| ())?;
    let key = PrivateKeyDer::from_pem_slice(&config("TANKHOR_APPLY_TLS_KEY")?).map_err(|_| ())?;
    let server = ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], key)
        .map_err(|_| ())?;
    let pin =
        CertificateDer::from_pem_slice(&config("TANKHOR_APPLY_PEER_CERT")?).map_err(|_| ())?;
    let mut link = StreamOwned::new(
        ServerConnection::new(Arc::new(server)).map_err(|_| ())?,
        socket,
    );
    while link.conn.is_handshaking() {
        link.conn.complete_io(&mut link.sock).map_err(|_| ())?;
    }
    if link.conn.peer_certificates().and_then(|c| c.first()) != Some(&pin) {
        return Err(());
    }
    Ok(link)
}
fn receive(link: &mut impl Read) -> Result<(Statement, Vec<u8>)> {
    let mut len = [0; 4];
    link.read_exact(&mut len).map_err(|_| ())?;
    let n = u32::from_be_bytes(len) as usize;
    if !(1..=LIMIT).contains(&n) {
        return Err(());
    }
    let mut data = vec![0; n];
    let mut sig = [0; 64];
    link.read_exact(&mut data).map_err(|_| ())?;
    link.read_exact(&mut sig).map_err(|_| ())?;
    Ok((verify(&data, &sig)?, data))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reconciled {
    database_instance: String,
    restore_generation: String,
    target_id: String,
    identity_binding: String,
    coordinator_id: kernel::ids::CoordinatorId,
}

fn hex_bytes<const N: usize>(value: &str) -> Result<[u8; N]> {
    let compact = value.replace('-', "");
    if compact.len() != N * 2 || !compact.is_ascii() {
        return Err(());
    }
    let mut out = [0; N];
    for (i, v) in out.iter_mut().enumerate() {
        *v = u8::from_str_radix(&compact[2 * i..2 * i + 2], 16).map_err(|_| ())?;
    }
    Ok(out)
}
fn reconcile(
    s: &Statement,
    payload: &[u8],
) -> Result<admin::ports::admin_repository::RestoreClaim> {
    let m: Reconciled =
        serde_json::from_slice(&config("TANKHOR_APPLY_RECONCILED")?).map_err(|_| ())?;
    if (
        &m.database_instance,
        &m.restore_generation,
        &m.target_id,
        &m.identity_binding,
    ) != (
        &s.database_instance,
        &s.restore_generation,
        &s.target_id,
        &s.identity_binding,
    ) {
        return Err(());
    }
    let instant = |v: u64| {
        time::OffsetDateTime::from_unix_timestamp(i64::try_from(v).map_err(|_| ())?).map_err(|_| ())
    };
    Ok(admin::ports::admin_repository::RestoreClaim {
        approval: hex_bytes(&s.approval_id)?,
        generation: hex_bytes(&s.restore_generation)?,
        database: hex_bytes(&s.database_instance)?,
        consumption: hex_bytes(&s.registry_consumption_id)?,
        target: m.target_id.parse().map_err(|_| ())?,
        identity: hex_bytes(&m.identity_binding)?,
        digest: digest::digest(&digest::SHA256, payload)
            .as_ref()
            .try_into()
            .map_err(|_| ())?,
        coordinator: m.coordinator_id,
        issued_at: instant(s.issued_at)?,
        expires_at: instant(s.expires_at)?,
    })
}
async fn apply(
    url: &str,
    claim: admin::ports::admin_repository::RestoreClaim,
    payload: &[u8],
) -> Result<bool> {
    use infra_postgres::{
        admin_repository::PostgresAdminRepository, audit_repository::PostgresAuditRepository,
        unit_of_work::PostgresUnitOfWork,
    };
    let uow = PostgresUnitOfWork::connect_lazy(url).map_err(|_| ())?;
    uow.verify_restricted_runtime_role().await.map_err(|_| ())?;
    let admins = PostgresAdminRepository::new(uow.clone());
    let audit = PostgresAuditRepository::new(uow.clone());
    let clock = infra_system::clock::SystemClock::new();
    let ids = infra_system::id_generator::SystemIdGenerator::new();
    // Authority is confined to the exact, already authenticated frame on this connection.
    let authorize = |bytes: &[u8]| {
        if bytes == payload {
            Ok(claim.clone())
        } else {
            Err(kernel::error::DomainError::forbidden(
                kernel::error::ErrorCode::PermissionDenied,
            ))
        }
    };
    let result = admin::application::restore_authorize_enrollment::RestoreAuthorizeEnrollment::new(
        &uow, &admins, &audit,
    )
    .with_authority(&authorize, &clock, &ids)
    .execute(claim.target, Some(payload))
    .await;
    uow.close().await;
    result.map_err(|_| ())
}
pub(super) fn run() -> ExitCode {
    let Ok(mut link) = peer() else {
        eprintln!("restore peer refused");
        return ExitCode::FAILURE;
    };
    let Ok((statement, payload)) = receive(&mut link) else {
        eprintln!("restore statement refused");
        return ExitCode::FAILURE;
    };
    let Ok(claim) = reconcile(&statement, &payload) else {
        eprintln!("restore mapping refused");
        return ExitCode::FAILURE;
    };
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("restore application reconciliation required");
        return ExitCode::FAILURE;
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    if let Ok(fresh) = rt.block_on(apply(&url, claim, &payload)) {
        let ack = if fresh {
            b"applied\n".as_slice()
        } else {
            b"already-applied\n"
        };
        if link.write_all(ack).and_then(|()| link.flush()).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    } else {
        eprintln!("restore grant refused");
        ExitCode::FAILURE
    }
}
