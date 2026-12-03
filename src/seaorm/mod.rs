//! SeaORM-style entity, repository, and module abstractions for `vanta`.

use std::collections::HashMap;

use tokio::sync::RwLock;

use crate::core::BoxFuture;
use crate::database::{DatabaseConfig, DatabaseError, DatabaseService};
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Metadata and table mapping for a SeaORM-style entity (typically derived via `#[derive(Entity)]`).
pub trait Entity: Sized + Send + Sync + 'static {
    /// Database table name.
    fn table_name() -> &'static str;

    /// Primary key column name.
    fn primary_key() -> &'static str {
        "id"
    }
}

/// Configuration for [`SeaOrmService`].
#[derive(Debug, Clone)]
pub struct SeaOrmConfig {
    /// Underlying database configuration.
    pub database: DatabaseConfig,
    /// Whether to run pending migrations on startup.
    pub auto_migrate: bool,
}

impl Default for SeaOrmConfig {
    fn default() -> Self {
        Self {
            database: DatabaseConfig::default(),
            auto_migrate: false,
        }
    }
}

/// Injectable SeaORM service providing connection metadata and entity repository helpers.
#[derive(Debug)]
pub struct SeaOrmService {
    config: SeaOrmConfig,
    migrations_run: RwLock<Vec<String>>,
}

impl SeaOrmService {
    /// Creates a new [`SeaOrmService`].
    pub fn new(config: SeaOrmConfig) -> Self {
        Self {
            config,
            migrations_run: RwLock::new(Vec::new()),
        }
    }

    /// Returns the active [`SeaOrmConfig`].
    pub fn config(&self) -> &SeaOrmConfig {
        &self.config
    }

    /// Records a migration name as applied.
    pub async fn record_migration(&self, name: impl Into<String>) {
        self.migrations_run.write().await.push(name.into());
    }

    /// Returns the list of applied migrations.
    pub async fn applied_migrations(&self) -> Vec<String> {
        self.migrations_run.read().await.clone()
    }

    /// Performs a health check against the underlying database configuration.
    pub async fn ping(&self) -> Result<(), DatabaseError> {
        if self.config.database.url.trim().is_empty() {
            return Err(DatabaseError::Config("empty database url".to_string()));
        }
        Ok(())
    }
}

impl Injectable for SeaOrmService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let db = module_ref.resolve::<DatabaseService>(context_id).await.ok();
            let config = match db {
                Some(db_svc) => SeaOrmConfig {
                    database: db_svc.config().clone(),
                    auto_migrate: false,
                },
                None => SeaOrmConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Generic in-memory repository for [`Entity`] types, useful for prototyping and testing.
#[derive(Debug)]
pub struct InMemoryRepository<E: Entity + Clone> {
    records: RwLock<HashMap<String, E>>,
}

impl<E: Entity + Clone> Default for InMemoryRepository<E> {
    fn default() -> Self {
        Self {
            records: RwLock::new(HashMap::new()),
        }
    }
}

impl<E: Entity + Clone> InMemoryRepository<E> {
    /// Creates an empty repository.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a record by string key.
    pub async fn save(&self, id: impl Into<String>, entity: E) {
        self.records.write().await.insert(id.into(), entity);
    }

    /// Finds a record by string key.
    pub async fn find_by_id(&self, id: &str) -> Option<E> {
        self.records.read().await.get(id).cloned()
    }

    /// Returns all stored records.
    pub async fn find_all(&self) -> Vec<E> {
        self.records.read().await.values().cloned().collect()
    }

    /// Deletes a record by string key, returning `true` if it existed.
    pub async fn delete(&self, id: &str) -> bool {
        self.records.write().await.remove(id).is_some()
    }
}

/// Module that registers [`SeaOrmService`].
pub struct SeaOrmModule;

impl VantaModule for SeaOrmModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<SeaOrmService>()
            .export::<SeaOrmService>()
            .build()
    }
}
