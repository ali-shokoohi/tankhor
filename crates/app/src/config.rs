//! Validated application environment and coherent adapter-mode configuration.

use std::collections::BTreeMap;

/// Operating environment (`TANKHOR_ENV`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeEnvironment {
    Development,
    Staging,
    Production,
}

/// Application-wide adapter selection (`TANKHOR_ADAPTERS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterMode {
    Real,
    Fake,
}

/// Sanitized configuration validation errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("missing required TANKHOR_ENV variable")]
    MissingEnvironment,
    #[error("invalid TANKHOR_ENV value; expected development, staging, or production")]
    InvalidEnvironment,
    #[error("invalid TANKHOR_ADAPTERS value; expected real or fake")]
    InvalidAdapterMode,
    #[error("per-group adapter override `{key}` is forbidden; use one TANKHOR_ADAPTERS mode")]
    PerGroupAdapterOverride { key: String },
    #[error("TANKHOR_ADAPTERS=fake is forbidden when TANKHOR_ENV=production")]
    ProductionRejectsFakeAdapters,
    #[error("deployment restore gate is not open")]
    RestoreGateClosed,
    #[error("missing or invalid end-user identity configuration")]
    InvalidIdentityConfiguration,
}

/// Validated application-wide mode and environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppConfig {
    environment: RuntimeEnvironment,
    adapter_mode: AdapterMode,
}

impl AppConfig {
    /// A deployment-owned file outside the database controls *new* listeners and workers.
    /// The operator must fence existing processes before starting a restore.
    /// # Errors
    /// Refuses startup on missing production configuration or an unreadable, malformed or closed gate.
    pub(crate) fn check_restore_gate(self) -> Result<(), ConfigError> {
        use std::{io::Read, path::PathBuf};
        let Some(path) = std::env::var_os("TANKHOR_RESTORE_GATE").map(PathBuf::from) else {
            return if self.environment == RuntimeEnvironment::Production {
                Err(ConfigError::RestoreGateClosed)
            } else {
                Ok(())
            };
        };
        if !path.is_absolute() || !path.is_file() {
            return Err(ConfigError::RestoreGateClosed);
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(6).read_to_end(&mut bytes))
            .map_err(|_| ConfigError::RestoreGateClosed)?;
        if bytes == b"open\n" {
            Ok(())
        } else {
            Err(ConfigError::RestoreGateClosed)
        }
    }

    /// Parses and validates configuration from process environment variables.
    ///
    /// # Errors
    ///
    /// Returns a [`ConfigError`] when `TANKHOR_ENV` or `TANKHOR_ADAPTERS` is missing or
    /// invalid, a per-group adapter override variable is present, or `fake` mode is
    /// requested in `production`.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_pairs(std::env::vars())
    }

    /// Parses and validates configuration from `(key, value)` pairs.
    ///
    /// # Errors
    ///
    /// Returns a [`ConfigError`] when `TANKHOR_ENV` or `TANKHOR_ADAPTERS` is missing or
    /// invalid, a per-group adapter override variable is present, or `fake` mode is
    /// requested in `production`.
    pub fn from_pairs<I, K, V>(pairs: I) -> Result<Self, ConfigError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut map = BTreeMap::new();
        for (raw_key, raw_val) in pairs {
            let key = raw_key.as_ref();
            if is_per_group_adapter_key(key) {
                return Err(ConfigError::PerGroupAdapterOverride {
                    key: key.to_owned(),
                });
            }
            map.insert(key.to_owned(), raw_val.as_ref().to_owned());
        }

        let environment = match map.get("TANKHOR_ENV").map(String::as_str) {
            None => return Err(ConfigError::MissingEnvironment),
            Some("development") => RuntimeEnvironment::Development,
            Some("staging") => RuntimeEnvironment::Staging,
            Some("production") => RuntimeEnvironment::Production,
            Some(_) => return Err(ConfigError::InvalidEnvironment),
        };

        let adapter_mode = match map.get("TANKHOR_ADAPTERS").map(String::as_str) {
            None | Some("real") => AdapterMode::Real,
            Some("fake") => AdapterMode::Fake,
            Some(_) => return Err(ConfigError::InvalidAdapterMode),
        };

        if environment == RuntimeEnvironment::Production && adapter_mode == AdapterMode::Fake {
            return Err(ConfigError::ProductionRejectsFakeAdapters);
        }

        Ok(Self {
            environment,
            adapter_mode,
        })
    }

    /// Validates configuration strictly before invoking any backend resource acquisition.
    ///
    /// # Errors
    ///
    /// Returns a validation or acquisition error, guaranteeing `acquire` is never called
    /// when configuration validation fails.
    pub fn load_and_acquire<I, K, V, T, E, F>(pairs: I, acquire: F) -> Result<T, E>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
        E: From<ConfigError>,
        F: FnOnce(Self) -> Result<T, E>,
    {
        let config = Self::from_pairs(pairs)?;
        acquire(config)
    }

    /// Returns whether a CLI subcommand requires runtime adapter/transport configuration.
    #[must_use]
    pub fn command_requires_runtime_config(command: &str) -> bool {
        command != "openapi"
    }

    #[must_use]
    pub const fn environment(self) -> RuntimeEnvironment {
        self.environment
    }

    #[must_use]
    pub const fn adapter_mode(self) -> AdapterMode {
        self.adapter_mode
    }
}

fn is_per_group_adapter_key(key: &str) -> bool {
    if key == "TANKHOR_ADAPTERS" || !key.starts_with("TANKHOR_") {
        return false;
    }
    key.starts_with("TANKHOR_ADAPTERS_") || key.contains("_ADAPTER")
}

/// Explicit end-user policy, separate from Console security settings.
pub(crate) struct IdentityPolicy {
    pub otp: identity::domain::otp::OtpPolicy,
    pub session: time::Duration,
    pub origin: time::Duration,
}

pub(crate) struct RealIdentityConfig {
    pub key: [u8; 32],
    pub kavenegar_template: String,
    pub sms_ir_template: u64,
    pub sms_ir_parameter: String,
    pub policy: IdentityPolicy,
}

impl RealIdentityConfig {
    pub fn from_env(console: &crate::composition::RealAccessConfig) -> Result<Self, ConfigError> {
        use identity::{domain::otp::OtpPolicy, ports::RatePolicy};
        use std::num::NonZeroU32;
        use time::Duration;

        let invalid = ConfigError::InvalidIdentityConfiguration;
        let required = |name: &str| {
            std::env::var(format!("TANKHOR_IDENTITY_{name}"))
                .ok()
                .filter(|value| !value.is_empty() && value.trim() == value)
                .ok_or_else(|| invalid.clone())
        };
        let count = |name: &str| {
            required(name)?
                .parse::<NonZeroU32>()
                .map_err(|_| invalid.clone())
        };
        let seconds = |name: &str| count(name).map(|n| Duration::seconds(i64::from(n.get())));
        let rate = |event: &str| {
            let phone_window = seconds(&format!("{event}_PHONE_WINDOW_SECONDS"))?;
            let network_window = seconds(&format!("{event}_NETWORK_WINDOW_SECONDS"))?;
            if phone_window != network_window {
                return Err(invalid.clone());
            }
            Ok(RatePolicy {
                phone_limit: count(&format!("{event}_PHONE_LIMIT"))?,
                network_limit: count(&format!("{event}_NETWORK_LIMIT"))?,
                window: phone_window,
            })
        };
        let secret = required("KEY")?;
        let mut key = [0_u8; 32];
        if secret.len() != key.len() * 2 || !secret.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid);
        }
        for (i, byte) in key.iter_mut().enumerate() {
            *byte =
                u8::from_str_radix(&secret[2 * i..2 * i + 2], 16).map_err(|_| invalid.clone())?;
        }
        let kavenegar_template = required("KAVENEGAR_TEMPLATE")?;
        let sms_ir_template = required("SMS_IR_TEMPLATE")?
            .parse::<u64>()
            .map_err(|_| invalid.clone())?;
        if key == console.encryption_key
            || key == [0; 32]
            || kavenegar_template == console.kavenegar_template
            || sms_ir_template == 0
            || sms_ir_template == console.sms_ir_template
        {
            return Err(invalid);
        }
        let ttl = seconds("OTP_TTL_SECONDS")?;
        let origin = seconds("ORIGIN_TTL_SECONDS")?;
        if origin <= ttl {
            return Err(invalid);
        }
        Ok(Self {
            key,
            kavenegar_template,
            sms_ir_template,
            sms_ir_parameter: required("SMS_IR_PARAMETER")?,
            policy: IdentityPolicy {
                otp: OtpPolicy::new(
                    ttl,
                    seconds("RESEND_SECONDS")?,
                    count("OTP_MAX_ATTEMPTS")?,
                    rate("SEND")?,
                    rate("VERIFY")?,
                )
                .map_err(|_| invalid.clone())?,
                session: seconds("SESSION_TTL_SECONDS")?,
                origin,
            },
        })
    }
}
