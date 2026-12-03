//! App-owned scheduled-publication worker composition and graceful command loop.
//!
//! The worker crate receives only the completed `ScheduledPublish` application service.
//! Adapter selection, trusted system-worker attribution, and runtime-role verification stay here.

use std::{num::NonZeroU32, sync::Arc};

use admin::{
    application::scheduled_publish::ScheduledPublish,
    ports::{
        admin_repository::AdminRepository, audit_repository::AuditRepository,
        change_repository::ChangeRepository, flag_repository::FlagRepository,
        publication_repository::PublicationRepository, settings_repository::SettingsRepository,
    },
};
use identity::{
    application::finalise_deletion::FinaliseDeletion,
    ports::{AccountRepository, AnalyticsRepository, IdentityAuditRepository, OperationKey},
};
use kernel::ports::{clock::Clock, id_generator::IdGenerator, unit_of_work::UnitOfWork};
use time::OffsetDateTime;
use worker::{identity_sweep::IdentitySweep, scheduled::ScheduledWorker};

use crate::{
    composition::{BackendGroup, CompositionError},
    config::{AppConfig, ConfigError},
    telemetry,
};

/// Coherent adapter group used by the scheduled worker.
pub struct WorkerComposition {
    uow: Arc<dyn UnitOfWork>,
    admins: Arc<dyn AdminRepository>,
    settings: Arc<dyn SettingsRepository>,
    flags: Arc<dyn FlagRepository>,
    changes: Arc<dyn ChangeRepository>,
    publications: Arc<dyn PublicationRepository>,
    audit: Arc<dyn AuditRepository>,
    identity_accounts: Arc<dyn AccountRepository>,
    identity_audit: Arc<dyn IdentityAuditRepository>,
    identity_analytics: Arc<dyn AnalyticsRepository>,
    /// Process-local durable relay position; never shared and never a second cursor
    /// store, because relayed diagnostics are re-derivable from the analytics table.
    relay_cursor: std::sync::Mutex<Option<(OffsetDateTime, OperationKey)>>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    backend: BackendGroup,
    delivery: Option<web::console::ConsoleServices>,
    real_uow: Option<infra_postgres::unit_of_work::PostgresUnitOfWork>,
    #[cfg(feature = "dev-fakes")]
    fake_store: Option<testkit::fakes::store::FakeStore>,
}

impl WorkerComposition {
    #[must_use]
    pub const fn backend(&self) -> BackendGroup {
        self.backend
    }

    /// Runs one bounded due-work iteration through the application service.
    ///
    /// # Errors
    /// Returns transaction, persistence, or clock failures from the service boundary.
    pub async fn run_once(&self) -> Result<usize, kernel::error::DomainError> {
        let publications = self.run_console().await?;
        self.sweep_identity(|| false).await?;
        self.relay_analytics().await?;
        Ok(publications)
    }

    /// Pages every committed analytics fact since the process cursor into the
    /// allowlisted diagnostics stream. A failed page leaves the cursor untouched so
    /// the next cycle retries the same durable order.
    async fn relay_analytics(&self) -> Result<(), kernel::error::DomainError> {
        let page = NonZeroU32::new(64).expect("nonzero relay page size");
        // The guard never crosses an await: this task owns the sole relay loop, so a
        // local copy that is written back after each page keeps the durable cursor exact.
        let mut cursor = *self
            .relay_cursor
            .lock()
            .expect("relay cursor mutex poisoned");
        loop {
            let result = telemetry::relay_committed(
                &*self.uow,
                &*self.identity_analytics,
                &mut cursor,
                page,
            )
            .await;
            // Write the cursor back on every exit path: scan or begin errors leave it
            // untouched (they precede any relay), and a successful page never replays.
            *self
                .relay_cursor
                .lock()
                .expect("relay cursor mutex poisoned") = cursor;
            let relayed = result?;
            if relayed < usize::try_from(page.get()).unwrap_or(usize::MAX) {
                return Ok(());
            }
        }
    }

    async fn sweep_identity(
        &self,
        stopping: impl FnMut() -> bool,
    ) -> Result<usize, kernel::error::DomainError> {
        IdentitySweep::new(
            FinaliseDeletion {
                uow: &*self.uow,
                clock: &*self.clock,
                accounts: &*self.identity_accounts,
                audit: &*self.identity_audit,
            },
            NonZeroU32::new(32).expect("nonzero worker page size"),
        )
        .run_once(stopping)
        .await
    }

    async fn run_console(&self) -> Result<usize, kernel::error::DomainError> {
        let service = ScheduledPublish {
            uow: self.uow.as_ref(),
            admins: self.admins.as_ref(),
            settings: self.settings.as_ref(),
            flags: self.flags.as_ref(),
            changes: self.changes.as_ref(),
            publications: self.publications.as_ref(),
            audit: self.audit.as_ref(),
            clock: self.clock.as_ref(),
            ids: self.ids.as_ref(),

            capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
        };
        let publications = ScheduledWorker::new(Box::new(service)).run_once().await?;
        if let Some(s) = &self.delivery {
            let otp = admin::application::request_admin_otp::RequestAdminOtp {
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
            otp.process_one().await?;
        }
        Ok(publications)
    }

    /// Verifies restricted runtime credentials before executing real work.
    ///
    /// # Errors
    /// Returns a role or connection error for the real backend.
    pub async fn verify_runtime_role(&self) -> Result<(), kernel::error::DomainError> {
        if let Some(uow) = &self.real_uow {
            uow.verify_restricted_runtime_role().await?;
        }
        Ok(())
    }

    /// Closes the real connection pool during graceful shutdown.
    pub async fn close(&self) {
        if let Some(uow) = &self.real_uow {
            uow.close().await;
        }
    }

    /// Shared fake store for debug integration fixtures; never available in release-only fakes.
    ///
    /// # Panics
    /// Panics when called on a real composition.
    #[cfg(feature = "dev-fakes")]
    #[must_use]
    pub fn store(&self) -> &testkit::fakes::store::FakeStore {
        self.fake_store
            .as_ref()
            .expect("fake store requested from real worker")
    }
}

/// Selects the complete real or fake worker backend after application config validation.
///
/// # Errors
/// Returns sanitized configuration/composition errors; production fake mode is rejected earlier.
pub fn compose_worker(config: &AppConfig) -> Result<WorkerComposition, CompositionError> {
    match config.adapter_mode() {
        crate::config::AdapterMode::Real => {
            let database_url = std::env::var("DATABASE_URL")
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or(CompositionError::InvalidAccessConfiguration)?;
            let mut worker = compose_real_worker(&database_url)?;
            let uow = worker
                .real_uow
                .clone()
                .ok_or(CompositionError::InvalidAccessConfiguration)?;
            worker.delivery = Some(
                crate::composition::compose_real_access_on(
                    crate::composition::RealAccessConfig::from_env()?,
                    uow,
                )?
                .services(),
            );
            Ok(worker)
        }
        crate::config::AdapterMode::Fake => compose_fake_worker(),
    }
}

/// Composes real PostgreSQL adapters over one lazy pool without adapter-to-adapter orchestration.
///
/// # Errors
/// Returns a sanitized error for invalid database configuration.
pub fn compose_real_worker(database_url: &str) -> Result<WorkerComposition, CompositionError> {
    use infra_postgres::{
        admin_repository::PostgresAdminRepository, audit_repository::PostgresAuditRepository,
        change_repository::PostgresChangeRepository, flag_repository::PostgresFlagRepository,
        publication_repository::PostgresPublicationRepository,
        settings_repository::PostgresSettingsRepository, unit_of_work::PostgresUnitOfWork,
    };

    let uow = PostgresUnitOfWork::connect_lazy(database_url)
        .map_err(|_| CompositionError::InvalidAccessConfiguration)?;
    Ok(WorkerComposition {
        uow: Arc::new(uow.clone()),
        admins: Arc::new(PostgresAdminRepository::new(uow.clone())),
        settings: Arc::new(PostgresSettingsRepository::new(uow.clone())),
        flags: Arc::new(PostgresFlagRepository::new(uow.clone())),
        changes: Arc::new(PostgresChangeRepository::new(uow.clone())),
        publications: Arc::new(PostgresPublicationRepository::new(uow.clone())),
        audit: Arc::new(PostgresAuditRepository::new(uow.clone())),
        identity_accounts: Arc::new(infra_postgres::identity::PostgresAccountRepository::new(
            uow.clone(),
        )),
        identity_audit: Arc::new(
            infra_postgres::identity::PostgresIdentityAuditRepository::new(uow.clone()),
        ),
        identity_analytics: Arc::new(infra_postgres::identity::PostgresAnalyticsRepository::new(
            uow.clone(),
        )),
        relay_cursor: std::sync::Mutex::new(None),
        clock: Arc::new(infra_system::clock::SystemClock::new()),
        ids: Arc::new(infra_system::id_generator::SystemIdGenerator::new()),
        backend: BackendGroup::Real,
        delivery: None,
        real_uow: Some(uow),
        #[cfg(feature = "dev-fakes")]
        fake_store: None,
    })
}

/// Composes deterministic fake adapters over one store without network or database access.
///
/// # Errors
/// Returns [`CompositionError::FakeAdaptersNotCompiled`] outside debug fake builds.
#[cfg(feature = "dev-fakes")]
pub fn compose_fake_worker() -> Result<WorkerComposition, CompositionError> {
    use testkit::fakes::{
        admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
        change_repository::FakeChangeRepository, clock::FixedClock,
        flag_repository::FakeFlagRepository, id_generator::SequenceIdGenerator,
        publication_repository::FakePublicationRepository,
        settings_repository::FakeSettingsRepository, store::FakeStore,
        unit_of_work::FakeUnitOfWork,
    };

    let store = FakeStore::new();
    Ok(WorkerComposition {
        uow: Arc::new(FakeUnitOfWork::new(store.clone())),
        admins: Arc::new(FakeAdminRepository::new(store.clone())),
        settings: Arc::new(FakeSettingsRepository::new(store.clone())),
        flags: Arc::new(FakeFlagRepository::new(store.clone())),
        changes: Arc::new(FakeChangeRepository::new(store.clone())),
        publications: Arc::new(FakePublicationRepository::new(store.clone())),
        audit: Arc::new(FakeAuditRepository::new(store.clone())),
        identity_accounts: Arc::new(testkit::fakes::identity::FakeAccountRepository::new(
            store.clone(),
        )),
        identity_audit: Arc::new(testkit::fakes::identity::FakeIdentityAuditRepository::new(
            store.clone(),
        )),
        identity_analytics: Arc::new(testkit::fakes::identity::FakeAnalyticsRepository::new(
            store.clone(),
        )),
        relay_cursor: std::sync::Mutex::new(None),
        clock: Arc::new(FixedClock::new(
            time::macros::datetime!(2026-01-01 00:00 UTC),
        )),
        ids: Arc::new(SequenceIdGenerator::new(100)),
        backend: BackendGroup::Fake,
        delivery: None,
        real_uow: None,
        fake_store: Some(store),
    })
}

#[cfg(not(feature = "dev-fakes"))]
pub fn compose_fake_worker() -> Result<WorkerComposition, CompositionError> {
    Err(CompositionError::FakeAdaptersNotCompiled)
}

/// Worker command failures with no sensitive configuration in diagnostics.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error("{0}")]
    Config(#[from] ConfigError),
    #[error("{0}")]
    Composition(#[from] CompositionError),
    #[error("scheduled worker failed: {0}")]
    Domain(#[from] kernel::error::DomainError),
}

/// Runs durable due-work iterations until SIGINT/SIGTERM, then closes the selected backend.
///
/// # Errors
/// Returns configuration, composition, role-verification, or due-work selection failures.
pub async fn run_from_env() -> Result<(), WorkerError> {
    let config = AppConfig::from_env()?;
    config.check_restore_gate()?;
    let composition = compose_worker(&config)?;
    composition.verify_runtime_role().await?;
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let signal_task = tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    });
    let mut stop_wait = stopped.clone();
    loop {
        tokio::select! {
            biased;
            _ = stop_wait.changed() => break,
            _ = interval.tick() => {
                if let Err(error) = composition.run_console().await {
                    signal_task.abort();
                    composition.close().await;
                    return Err(error.into());
                }
                if let Err(error) = composition.sweep_identity(|| *stopped.borrow()).await {
                    tracing::warn!(code = ?error.code(), "identity sweep will retry");
                }
                if let Err(error) = composition.relay_analytics().await {
                    tracing::warn!(code = ?error.code(), "analytics relay will retry");
                }
            }
        }
    }
    composition.close().await;
    Ok(())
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
