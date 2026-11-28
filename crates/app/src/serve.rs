//! HTTP server startup for `app serve`.
//!
//! Validates [`AppConfig`] (rejecting `production` + `fake` strictly before any resource or
//! socket acquisition) and [`TransportPolicy`], composes delivered foundational services, binds
//! the local TCP listener, announces readiness, and serves cleanly until shutdown signal.

use std::io::{self, Write};
use std::net::SocketAddr;

use tokio::net::TcpListener;

use crate::composition::{CompositionError, compose_console};
use crate::config::{AppConfig, ConfigError};
use crate::foundation::{FoundationError, build_foundation_router};
use crate::transport_policy::{TransportPolicy, TransportPolicyError};

/// Environment variable specifying the TCP bind address for `app serve` (defaults to `127.0.0.1:8080`).
pub const ENV_HTTP_BIND: &str = "TANKHOR_HTTP_BIND";

/// Optional environment variable specifying the expected canonical console origin (defaults to
/// `http://<local_addr>` when unset in local development).
pub const ENV_HTTP_ORIGIN: &str = "TANKHOR_HTTP_ORIGIN";

/// Default loopback bind address when [`ENV_HTTP_BIND`] is unset.
pub const DEFAULT_HTTP_BIND: &str = "127.0.0.1:8080";

/// Errors returned by `app serve`.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// Application environment or adapter-mode validation failed.
    #[error("{0}")]
    Config(#[from] ConfigError),
    /// Bounded HTTP transport policy validation failed.
    #[error("{0}")]
    TransportPolicy(#[from] TransportPolicyError),
    /// Invalid `TANKHOR_HTTP_BIND` socket address.
    #[error("invalid {ENV_HTTP_BIND} socket address `{value}`")]
    InvalidBindAddress {
        /// Rejected socket address string.
        value: String,
    },
    /// Runtime adapter composition failed.
    #[error("{0}")]
    Composition(#[from] CompositionError),
    /// Foundational router assembly failed.
    #[error("{0}")]
    Foundation(#[from] FoundationError),
    /// Listener bind or server I/O error.
    #[error("HTTP server I/O failure: {0}")]
    Io(#[from] io::Error),
}

fn bind_address() -> Result<SocketAddr, ServeError> {
    let value = std::env::var(ENV_HTTP_BIND).unwrap_or_else(|_| DEFAULT_HTTP_BIND.to_owned());
    value
        .trim()
        .parse()
        .map_err(|_| ServeError::InvalidBindAddress { value })
}

/// Validates environment configuration before acquiring any sockets or resources, then binds
/// and runs the foundational HTTP server until `SIGINT` / `SIGTERM`.
///
/// # Errors
///
/// Returns [`ServeError`] if configuration, transport policy, adapter composition, or socket
/// binding fails.
pub async fn run_from_env() -> Result<(), ServeError> {
    // 1. Validate environment & adapter mode FIRST (rejects production + fake before any socket/DB).
    let config = AppConfig::from_env()?;
    config.check_restore_gate()?;
    let transport_policy = TransportPolicy::from_env()?;
    let bind_addr = bind_address()?;
    let configured_origin = std::env::var(ENV_HTTP_ORIGIN).ok();
    let fixture = std::env::var_os("TANKHOR_LOCAL_FIXTURE");
    let trusted_peers = std::env::var_os("TANKHOR_TRUSTED_PROXY_IPS");
    let ingress = if config.environment() == crate::config::RuntimeEnvironment::Production {
        Some(
            trusted_peers
                .as_deref()
                .and_then(|v| v.to_str())
                .and_then(web::console::request_context::TrustedProxyPeers::parse)
                .ok_or(CompositionError::InvalidAccessConfiguration)?,
        )
    } else if trusted_peers.is_some() {
        return Err(CompositionError::InvalidAccessConfiguration.into());
    } else {
        None
    };

    // 2. Compose application-wide adapters (no external connections in fake mode).
    let (composition, access) = if let Some(fixture) = &fixture {
        if (fixture != "enrolled-totp" && fixture != "pending-passkey")
            || config.environment() != crate::config::RuntimeEnvironment::Development
            || config.adapter_mode() != crate::config::AdapterMode::Fake
            || !bind_addr.ip().is_loopback()
            || configured_origin.is_some()
        {
            return Err(CompositionError::InvalidAccessConfiguration.into());
        }
        #[cfg(feature = "dev-fakes")]
        {
            let operator = std::env::var("TANKHOR_FIXTURE_OPERATOR_ID")
                .ok()
                .and_then(|id| id.parse().ok())
                .ok_or(CompositionError::InvalidAccessConfiguration)?;
            crate::composition::compose_enrolled_fixture(operator, fixture == "enrolled-totp")
                .await?
        }
        #[cfg(not(feature = "dev-fakes"))]
        return Err(CompositionError::FakeAdaptersNotCompiled.into());
    } else {
        compose_console(&config)?
    };

    let services = access.services();
    let configured_origin = if config.adapter_mode() == crate::config::AdapterMode::Real {
        let canonical = services.policy.origin();
        if configured_origin
            .as_deref()
            .is_some_and(|other| other != canonical)
        {
            return Err(CompositionError::InvalidAccessConfiguration.into());
        }
        Some(canonical.to_owned())
    } else if fixture.as_deref() == Some(std::ffi::OsStr::new("pending-passkey")) {
        Some(services.policy.origin().to_owned())
    } else {
        configured_origin
    };

    // Only local fake mode derives a development origin from its listener.
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let expected_origin = configured_origin
        .filter(|val| !val.trim().is_empty())
        .unwrap_or_else(|| format!("http://{local_addr}"));

    let router = build_foundation_router(
        config.environment(),
        transport_policy,
        &expected_origin,
        composition.health_probe(),
        services.clone(),
    )?;

    // Announce bound address and flush stdout immediately so process supervisors/tests observe readiness.
    let router = match ingress {
        Some(peers) => router.layer(axum::middleware::from_fn_with_state(
            peers,
            web::console::request_context::require_ingress,
        )),
        None => router,
    };
    {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "TANKHOR_LISTENING {local_addr}")?;
        stdout.flush()?;
    }

    let server = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal());
    #[cfg(feature = "dev-fakes")]
    if config.adapter_mode() == crate::config::AdapterMode::Fake {
        tokio::select! {
            result = server => result?,
            result = pump_local_intents(&services, std::env::var_os("TANKHOR_LOCAL_FIXTURE").is_some()) => return result,
        }
        return Ok(());
    }
    server.await?;

    Ok(())
}

/// In-memory stores cannot be shared with a separate worker process. Supervise
/// this loop alongside the debug server; neither its creation nor its lifetime
/// is tied to an HTTP request.
#[cfg(feature = "dev-fakes")]
async fn pump_local_intents(
    s: &web::console::ConsoleServices,
    announce: bool,
) -> Result<(), ServeError> {
    let service = admin::application::request_admin_otp::RequestAdminOtp {
        uow: &*s.uow,
        admins: &*s.admins,
        rates: &*s.rates,
        otps: &*s.otps,
        audits: &*s.audit,
        authenticator: &*s.authenticator,
        clock: &*s.clock,
        ids: &*s.ids,
        primary: &*s.primary_sms,
        secondary: &*s.secondary_sms,
        policy: &s.policy,
    };
    let mut timer = tokio::time::interval(std::time::Duration::from_millis(100));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        let processed = service
            .process_one()
            .await
            .map_err(|_| io::Error::other("local delivery worker failed"))?;
        if processed && announce {
            let mut output = io::stdout().lock();
            writeln!(output, "TANKHOR_FIXTURE_WORKER_TURN")?;
            output.flush()?;
        }
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut sigterm = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = sigterm.recv() => {},
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
