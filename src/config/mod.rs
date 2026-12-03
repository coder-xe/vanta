//! Typed configuration loading for `vanta` applications.
//!
//! Provides [`ConfigService`], [`ConfigModule`], [`Config`], [`FromSetting`],
//! and [`ConfigError`], along with the `#[config]` attribute macro.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::RwLock;

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Errors produced when loading or parsing configuration values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// A required configuration key was not found.
    MissingKey { key: String },
    /// A configuration value could not be parsed into the target type.
    InvalidValue { key: String, message: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey { key } => write!(f, "missing required config key `{key}`"),
            Self::InvalidValue { key, message } => {
                write!(f, "invalid config value for `{key}`: {message}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<ConfigError> for CoreError {
    fn from(err: ConfigError) -> Self {
        CoreError::BootstrapFailed(err.to_string())
    }
}

/// Trait for types that can be parsed from a string configuration setting.
pub trait FromSetting: Sized {
    /// Parses `raw` for `key` into `Self`.
    fn from_setting(key: &str, raw: &str) -> Result<Self, ConfigError>;
}

impl FromSetting for String {
    fn from_setting(_key: &str, raw: &str) -> Result<Self, ConfigError> {
        Ok(raw.to_string())
    }
}

impl FromSetting for bool {
    fn from_setting(key: &str, raw: &str) -> Result<Self, ConfigError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(ConfigError::InvalidValue {
                key: key.to_string(),
                message: format!("expected boolean, got `{raw}`"),
            }),
        }
    }
}

macro_rules! impl_from_setting_parse {
    ($($ty:ty),* $(,)?) => {
        $(
            impl FromSetting for $ty {
                fn from_setting(key: &str, raw: &str) -> Result<Self, ConfigError> {
                    raw.trim().parse::<$ty>().map_err(|err| ConfigError::InvalidValue {
                        key: key.to_string(),
                        message: err.to_string(),
                    })
                }
            }
        )*
    };
}

impl_from_setting_parse!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

impl<T: FromSetting> FromSetting for Vec<T> {
    fn from_setting(key: &str, raw: &str) -> Result<Self, ConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        trimmed
            .split(',')
            .map(|part| T::from_setting(key, part.trim()))
            .collect()
    }
}

/// Trait implemented by typed configuration structs (typically via `#[config(prefix = "...")]`).
pub trait Config: Sized + Send + Sync + 'static {
    /// Environment variable prefix for this config struct (empty if none).
    fn prefix() -> &'static str;

    /// Loads this config struct from `service`.
    fn from_env(service: &ConfigService) -> Result<Self, ConfigError>;
}

/// Runtime configuration service backed by environment variables, `.env` files, and overrides.
#[derive(Debug, Default)]
pub struct ConfigService {
    overrides: RwLock<HashMap<String, String>>,
    dotenv_values: RwLock<HashMap<String, String>>,
}

impl ConfigService {
    /// Creates a new `ConfigService` and loads `.env` from the current directory if present.
    pub fn new() -> Self {
        let service = Self::default();
        let _ = service.load_dotenv(".env");
        service
    }

    /// Loads key-value pairs from a `.env` file if it exists.
    pub fn load_dotenv(&self, path: impl AsRef<Path>) -> std::io::Result<usize> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(0);
        }
        let content = std::fs::read_to_string(path)?;
        let mut map = self.dotenv_values.write().expect("dotenv lock poisoned");
        let mut count = 0;
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("export ").unwrap_or(line).trim();
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_string();
                let mut val = v.trim().to_string();
                if ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
                    && val.len() >= 2
                {
                    val = val[1..val.len() - 1].to_string();
                }
                map.insert(key, val);
                count += 1;
            }
        }
        Ok(count)
    }

    /// Sets an in-memory override for `key` (useful in tests or programmatic setup).
    pub fn set_override(&self, key: impl Into<String>, value: impl Into<String>) {
        self.overrides
            .write()
            .expect("overrides lock poisoned")
            .insert(key.into(), value.into());
    }

    /// Returns the raw string value for `key`, checking overrides, process env, then `.env`.
    pub fn get(&self, key: &str) -> Option<String> {
        if let Some(val) = self.overrides.read().expect("overrides lock poisoned").get(key) {
            return Some(val.clone());
        }
        if let Ok(val) = std::env::var(key) {
            return Some(val);
        }
        self.dotenv_values
            .read()
            .expect("dotenv lock poisoned")
            .get(key)
            .cloned()
    }

    /// Returns the raw string value for `key`, or `default` if absent.
    pub fn get_or(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or_else(|| default.to_string())
    }

    /// Parses `key` into `T` using [`FromSetting`].
    pub fn get_parsed<T: FromSetting>(&self, key: &str) -> Result<T, ConfigError> {
        let raw = self.get(key).ok_or_else(|| ConfigError::MissingKey {
            key: key.to_string(),
        })?;
        T::from_setting(key, &raw)
    }

    /// Parses `key` into `T` if present, returning `Ok(None)` if absent.
    pub fn get_optional<T: FromSetting>(&self, key: &str) -> Result<Option<T>, ConfigError> {
        match self.get(key) {
            Some(raw) => T::from_setting(key, &raw).map(Some),
            None => Ok(None),
        }
    }

    /// Parses `key` as JSON into `T`.
    pub fn json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<T, ConfigError> {
        let raw = self.get(key).ok_or_else(|| ConfigError::MissingKey {
            key: key.to_string(),
        })?;
        serde_json::from_str(&raw).map_err(|err| ConfigError::InvalidValue {
            key: key.to_string(),
            message: err.to_string(),
        })
    }

    /// Loads a typed [`Config`] struct from this service.
    pub fn load<C: Config>(&self) -> Result<C, ConfigError> {
        C::from_env(self)
    }

    /// Returns the current environment name (`APP_ENV`, `RUST_ENV`, or `"development"`).
    pub fn environment(&self) -> String {
        self.get("APP_ENV")
            .or_else(|| self.get("RUST_ENV"))
            .unwrap_or_else(|| "development".to_string())
    }

    /// Returns `true` when [`Self::environment`] is `"production"` or `"prod"`.
    pub fn is_production(&self) -> bool {
        matches!(
            self.environment().to_ascii_lowercase().as_str(),
            "production" | "prod"
        )
    }
}

impl Injectable for ConfigService {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(ConfigService::new()) })
    }
}

/// Module that registers [`ConfigService`] as a global provider.
pub struct ConfigModule;

impl VantaModule for ConfigModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<ConfigService>()
            .export::<ConfigService>()
            .build()
    }
}
