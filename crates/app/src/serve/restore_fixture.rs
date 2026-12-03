//! Pipe-only control for the disposable browser restore case. Never mounts an HTTP route.

use std::{io, sync::Arc};

use identity::{
    application::{
        access::AccountView,
        request_deletion::{Confirmation, Disclosure, DisclosureQuote, RequestDeletion},
        services::IdentityServices,
    },
    ports::{AccountState, Bearer, OperationKey, Tokens},
};
use kernel::{error::DomainError, ports::unit_of_work::TransactionMode};
use testkit::fakes::clock::FixedClock;
use time::{Duration, OffsetDateTime};

use crate::{
    composition::{CompositionError, RealAccessConfig},
    config::{AdapterMode, AppConfig, RuntimeEnvironment},
};

const ENV: &str = "TANKHOR_FIXTURE_RESTORE_PIPE";

pub(super) fn requested() -> bool {
    std::env::var_os(ENV).is_some()
}

pub(super) fn prepare(
    config: AppConfig,
    loopback: bool,
) -> Result<Option<Arc<FixedClock>>, CompositionError> {
    if !requested() {
        return Ok(None);
    }
    let invalid = || CompositionError::InvalidAccessConfiguration;
    if !loopback
        || config.environment() != RuntimeEnvironment::Development
        || std::env::var(ENV).as_deref() != Ok("1")
    {
        return Err(invalid());
    }
    match config.adapter_mode() {
        AdapterMode::Fake => {
            if std::env::var("TANKHOR_LOCAL_FIXTURE").as_deref() != Ok("enrolled-totp")
                || std::env::var_os("TANKHOR_FIXTURE_IDENTITY_SOCKET").is_none()
            {
                return Err(invalid());
            }
        }
        AdapterMode::Real => {
            let real = RealAccessConfig::from_env()?;
            // The guarded launcher alone owns this DB and relay. Never accept a developer URL.
            let Some((authority, database)) = real.database_url.split_once("@127.0.0.1:16432/")
            else {
                return Err(invalid());
            };
            if !authority.starts_with("postgresql://tankhor_fixture_runtime:")
                || !database
                    .strip_prefix("tankhor_browser_")
                    .is_some_and(|name| {
                        name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                || !local_provider(&real.kavenegar_url)
                || !local_provider(&real.sms_ir_url)
                || real.kavenegar_url == real.sms_ir_url
            {
                return Err(invalid());
            }
        }
    }
    Ok(Some(Arc::new(FixedClock::new(
        time::macros::datetime!(2026-01-01 00:00 UTC),
    ))))
}

fn local_provider(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|port| port.parse::<u16>().ok())
        .is_some_and(|port| port != 0)
}

pub(super) async fn run(
    services: IdentityServices,
    settings: Arc<dyn admin::ports::settings_repository::SettingsRepository>,
    clock: Arc<FixedClock>,
) -> io::Result<()> {
    use std::io::{Read as _, Write as _};

    // One fixed-size command carries exactly two existing synthetic browser credentials.
    // The pipe is inherited from Playwright. Neither credentials nor errors are printed.
    let input = tokio::task::spawn_blocking(|| {
        let mut frame = [0u8; 64];
        io::stdin().read_exact(&mut frame)?;
        Ok::<_, io::Error>(frame)
    })
    .await??;
    let (a, b) = input.split_at(32);
    let (report, restore_at, original) = begin(
        &services,
        &*settings,
        &Bearer::from_bytes(a.try_into().map_err(|_| refusal())?),
        &Bearer::from_bytes(b.try_into().map_err(|_| refusal())?),
    )
    .await?;
    {
        let mut out = io::stdout().lock();
        writeln!(out, "TANKHOR_FIXTURE_RESTORE_PENDING {report}")?;
        out.flush()?;
    }
    let advance = tokio::task::spawn_blocking(|| {
        let mut command = [0];
        io::stdin().read_exact(&mut command)?;
        Ok::<_, io::Error>(command[0])
    })
    .await??;
    if advance != b'R' {
        return Err(refusal());
    }
    clock.set(restore_at);
    {
        let mut out = io::stdout().lock();
        writeln!(out, "TANKHOR_FIXTURE_RESTORE_READY")?;
        out.flush()?;
    }
    let observed = tokio::task::spawn_blocking(|| {
        let mut input = io::stdin().lock();
        let mut command = [0];
        if input.read(&mut command)? == 0 {
            return Ok(None);
        }
        if command[0] != b'A' {
            return Err(refusal());
        }
        let mut bearer = [0; 32];
        input.read_exact(&mut bearer)?;
        Ok(Some(Bearer::from_bytes(bearer)))
    })
    .await??;
    if let Some(bearer) = observed {
        let same = services
            .access()
            .execute(Some(&bearer))
            .await
            .map_err(checked)?
            == Some(original);
        let mut out = io::stdout().lock();
        writeln!(out, "TANKHOR_FIXTURE_RESTORE_SAME {same}")?;
        out.flush()?;
    }
    Ok(())
}

fn refusal() -> io::Error {
    io::Error::other("guarded restore fixture refused")
}

fn checked(_: DomainError) -> io::Error {
    refusal()
}

async fn begin(
    s: &IdentityServices,
    settings: &dyn admin::ports::settings_repository::SettingsRepository,
    a: &Bearer,
    b: &Bearer,
) -> io::Result<(serde_json::Value, OffsetDateTime, AccountView)> {
    let access = s.access();
    let a_view = access
        .execute(Some(a))
        .await
        .map_err(checked)?
        .ok_or_else(refusal)?;
    let b_view = access
        .execute(Some(b))
        .await
        .map_err(checked)?
        .ok_or_else(refusal)?;
    if a_view.account != b_view.account || a == b {
        return Err(refusal());
    }
    let deletion = RequestDeletion {
        access,
        settings,
        otps: &*s.otps,
        analytics: &*s.analytics,
        ids: &*s.ids,
        review_lifetime: Duration::minutes(2),
    };
    let quote = DisclosureQuote {
        account: a_view.account,
        amount: Tokens(120),
        decision: OperationKey::new([1; 32]),
    };
    let Disclosure::Reviewed(review) = deletion.review(a, Some(quote)).await.map_err(checked)?
    else {
        return Err(refusal());
    };
    let Confirmation::Confirmed(frozen) = deletion
        .confirm(a, &review, Some(quote), OperationKey::new([2; 32]), true)
        .await
        .map_err(checked)?
    else {
        return Err(refusal());
    };
    let mut tx = s
        .uow
        .begin(TransactionMode::ReadOnly)
        .await
        .map_err(checked)?;
    let account = s
        .accounts
        .lock_account(&mut tx, a_view.account)
        .await
        .map_err(checked)?
        .ok_or_else(refusal)?;
    let digest = s.crypto.digest_bearer(b).await.map_err(checked)?;
    let session = s
        .sessions
        .find_session(&mut tx, digest)
        .await
        .map_err(checked)?
        .ok_or_else(refusal)?;
    let stored = s
        .accounts
        .lock_pending_deletion(&mut tx, frozen.id)
        .await
        .map_err(checked)?
        .ok_or_else(refusal)?;
    let restore_at = stored.accepted_at + Duration::days(29);
    if account.state != AccountState::PendingDeletion(stored.id)
        || session.account != account.id
        || session.revoked_at != Some(stored.accepted_at)
        || stored.deadline != review.deadline()
        || session.expires_at <= restore_at
    {
        return Err(refusal());
    }
    let millis = |t: OffsetDateTime| t.unix_timestamp_nanos() / 1_000_000;
    Ok((
        serde_json::json!({
            "sameAccount": true,
            "state": "pending",
            "generation": account.generation,
            "previousGeneration": session.generation,
            "deadline": millis(stored.deadline),
            "acceptedAt": millis(stored.accepted_at),
            "restoreAt": millis(restore_at),
            "sessionBExpiresAt": millis(session.expires_at),
        }),
        restore_at,
        a_view,
    ))
}
