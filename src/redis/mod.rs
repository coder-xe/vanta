//! Redis client configuration, key-value store with TTL, and pub/sub for `vanta`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tokio::sync::{RwLock, broadcast};

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Redis connection configuration.
#[derive(Debug, Clone)]
pub struct RedisConfig {
    /// Redis connection URL (e.g. `redis://127.0.0.1:6379`).
    pub url: String,
    /// Optional key prefix applied to all keys.
    pub key_prefix: Option<String>,
}

impl Default for RedisConfig {
    fn default() -> Self {
        Self {
            url: "redis://127.0.0.1:6379".to_string(),
            key_prefix: None,
        }
    }
}

impl RedisConfig {
    /// Loads [`RedisConfig`] from [`ConfigService`] (`REDIS_URL`, `REDIS_PREFIX`).
    pub fn from_config(config: &ConfigService) -> Self {
        Self {
            url: config.get_or("REDIS_URL", "redis://127.0.0.1:6379"),
            key_prefix: config.get("REDIS_PREFIX"),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    value: String,
    expires_at: Option<Instant>,
}

/// Injectable Redis service with key-value operations, TTL expiration, and pub/sub channels.
#[derive(Debug)]
pub struct RedisService {
    config: RedisConfig,
    store: RwLock<HashMap<String, Entry>>,
    channels: RwLock<HashMap<String, broadcast::Sender<String>>>,
}

impl RedisService {
    /// Creates a new [`RedisService`].
    pub fn new(config: RedisConfig) -> Self {
        Self {
            config,
            store: RwLock::new(HashMap::new()),
            channels: RwLock::new(HashMap::new()),
        }
    }

    /// Returns the active [`RedisConfig`].
    pub fn config(&self) -> &RedisConfig {
        &self.config
    }

    fn prefixed(&self, key: &str) -> String {
        match &self.config.key_prefix {
            Some(prefix) if !prefix.is_empty() => format!("{prefix}:{key}"),
            _ => key.to_string(),
        }
    }

    /// Sets `key` to `value` with an optional TTL.
    pub async fn set(&self, key: &str, value: impl Into<String>, ttl: Option<Duration>) {
        let full_key = self.prefixed(key);
        let expires_at = ttl.map(|d| Instant::now() + d);
        self.store.write().await.insert(
            full_key,
            Entry {
                value: value.into(),
                expires_at,
            },
        );
    }

    /// Gets the value for `key`, returning `None` if missing or expired.
    pub async fn get(&self, key: &str) -> Option<String> {
        let full_key = self.prefixed(key);
        let mut store = self.store.write().await;
        if let Some(entry) = store.get(&full_key) {
            if let Some(exp) = entry.expires_at
                && Instant::now() >= exp
            {
                store.remove(&full_key);
                return None;
            }
            return Some(entry.value.clone());
        }
        None
    }

    /// Deletes `key`, returning `true` if it existed.
    pub async fn del(&self, key: &str) -> bool {
        let full_key = self.prefixed(key);
        self.store.write().await.remove(&full_key).is_some()
    }

    /// Publishes `message` to `channel`, returning the number of active subscribers.
    pub async fn publish(&self, channel: &str, message: impl Into<String>) -> usize {
        let channels = self.channels.read().await;
        if let Some(tx) = channels.get(channel) {
            tx.send(message.into()).unwrap_or(0)
        } else {
            0
        }
    }

    /// Subscribes to `channel` and returns a broadcast receiver.
    pub async fn subscribe(&self, channel: &str) -> broadcast::Receiver<String> {
        let mut channels = self.channels.write().await;
        let tx = channels
            .entry(channel.to_string())
            .or_insert_with(|| broadcast::channel(64).0);
        tx.subscribe()
    }
}

impl Injectable for RedisService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => RedisConfig::from_config(&cfg),
                None => RedisConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Module that registers [`RedisService`].
pub struct RedisModule;

impl VantaModule for RedisModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<RedisService>()
            .export::<RedisService>()
            .build()
    }
}
