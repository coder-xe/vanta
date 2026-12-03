//! Rate limiting (throttling) service and module for `vanta`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tokio::sync::RwLock;

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Configuration for [`ThrottlerService`].
#[derive(Debug, Clone, Copy)]
pub struct ThrottlerConfig {
    /// Maximum number of requests allowed per window.
    pub limit: u64,
    /// Time window duration.
    pub ttl: Duration,
}

impl Default for ThrottlerConfig {
    fn default() -> Self {
        Self {
            limit: 60,
            ttl: Duration::from_secs(60),
        }
    }
}

impl ThrottlerConfig {
    /// Loads [`ThrottlerConfig`] from [`ConfigService`] (`THROTTLE_LIMIT`, `THROTTLE_TTL_SECS`).
    pub fn from_config(config: &ConfigService) -> Self {
        let mut cfg = Self::default();
        if let Ok(Some(limit)) = config.get_optional::<u64>("THROTTLE_LIMIT") {
            cfg.limit = limit;
        }
        if let Ok(Some(secs)) = config.get_optional::<u64>("THROTTLE_TTL_SECS") {
            cfg.ttl = Duration::from_secs(secs);
        }
        cfg
    }
}

#[derive(Debug, Clone, Copy)]
struct Window {
    count: u64,
    reset_at: Instant,
}

/// Injectable fixed-window rate limiter keyed by client/route identifier.
#[derive(Debug)]
pub struct ThrottlerService {
    config: ThrottlerConfig,
    windows: RwLock<HashMap<String, Window>>,
}

impl ThrottlerService {
    /// Creates a new [`ThrottlerService`].
    pub fn new(config: ThrottlerConfig) -> Self {
        Self {
            config,
            windows: RwLock::new(HashMap::new()),
        }
    }

    /// Checks and increments the counter for `key`, returning `true` if allowed.
    pub async fn check(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut guard = self.windows.write().await;
        let entry = guard.entry(key.to_string()).or_insert(Window {
            count: 0,
            reset_at: now + self.config.ttl,
        });
        if now >= entry.reset_at {
            entry.count = 0;
            entry.reset_at = now + self.config.ttl;
        }
        if entry.count < self.config.limit {
            entry.count += 1;
            true
        } else {
            false
        }
    }
}

impl Injectable for ThrottlerService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => ThrottlerConfig::from_config(&cfg),
                None => ThrottlerConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Module that registers [`ThrottlerService`] as a global provider.
pub struct ThrottlerModule;

impl VantaModule for ThrottlerModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<ThrottlerService>()
            .export::<ThrottlerService>()
            .build()
    }
}
