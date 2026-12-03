//! Database configuration, pool settings, and connection lifecycle for `vanta`.

use std::fmt;
use std::time::Duration;

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Errors returned by database operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatabaseError {
    /// Missing or invalid database configuration.
    Config(String),
    /// Connection or pool initialization failure.
    Connection(String),
    /// Query or transaction execution failure.
    Query(String),
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "database config error: {msg}"),
            Self::Connection(msg) => write!(f, "database connection error: {msg}"),
            Self::Query(msg) => write!(f, "database query error: {msg}"),
        }
    }
}

impl std::error::Error for DatabaseError {}

impl From<DatabaseError> for CoreError {
    fn from(err: DatabaseError) -> Self {
        CoreError::BootstrapFailed(err.to_string())
    }
}

/// Connection pool tuning parameters.
#[derive(Debug, Clone)]
pub struct PoolConfig {
    /// Minimum number of idle connections maintained by the pool.
    pub min_connections: u32,
    /// Maximum number of connections allowed in the pool.
    pub max_connections: u32,
    /// Timeout when acquiring a connection from the pool.
    pub acquire_timeout: Duration,
    /// Maximum idle lifetime before a connection is recycled.
    pub idle_timeout: Option<Duration>,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            min_connections: 1,
            max_connections: 16,
            acquire_timeout: Duration::from_secs(10),
            idle_timeout: Some(Duration::from_secs(300)),
        }
    }
}

/// Database connection configuration.
#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    /// Connection URL (e.g. `postgres://...` or `sqlite::memory:`).
    pub url: String,
    /// Pool settings.
    pub pool: PoolConfig,
    /// Whether to log SQL statements.
    pub sql_logging: bool,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: "sqlite::memory:".to_string(),
            pool: PoolConfig::default(),
            sql_logging: false,
        }
    }
}

impl DatabaseConfig {
    /// Loads [`DatabaseConfig`] from [`ConfigService`] (`DATABASE_URL`, `DATABASE_MAX_CONNECTIONS`, etc.).
    pub fn from_config(config: &ConfigService) -> Self {
        let mut cfg = Self::default();
        if let Some(url) = config.get("DATABASE_URL") {
            cfg.url = url;
        }
        if let Ok(Some(max)) = config.get_optional::<u32>("DATABASE_MAX_CONNECTIONS") {
            cfg.pool.max_connections = max;
        }
        if let Ok(Some(min)) = config.get_optional::<u32>("DATABASE_MIN_CONNECTIONS") {
            cfg.pool.min_connections = min;
        }
        if let Ok(Some(logging)) = config.get_optional::<bool>("DATABASE_SQL_LOGGING") {
            cfg.sql_logging = logging;
        }
        cfg
    }
}

/// Injectable database service holding the active [`DatabaseConfig`].
#[derive(Debug, Clone)]
pub struct DatabaseService {
    config: DatabaseConfig,
}

impl DatabaseService {
    /// Creates a new [`DatabaseService`] with the given configuration.
    pub fn new(config: DatabaseConfig) -> Self {
        Self { config }
    }

    /// Returns the active [`DatabaseConfig`].
    pub fn config(&self) -> &DatabaseConfig {
        &self.config
    }

    /// Returns the configured connection URL.
    pub fn url(&self) -> &str {
        &self.config.url
    }

    /// Performs a lightweight configuration/readiness check.
    pub async fn health_check(&self) -> Result<(), DatabaseError> {
        if self.config.url.trim().is_empty() {
            return Err(DatabaseError::Config("DATABASE_URL is empty".to_string()));
        }
        Ok(())
    }
}

impl Injectable for DatabaseService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => DatabaseConfig::from_config(&cfg),
                None => DatabaseConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Module that registers [`DatabaseService`].
pub struct DatabaseModule;

impl VantaModule for DatabaseModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<DatabaseService>()
            .export::<DatabaseService>()
            .build()
    }
}
