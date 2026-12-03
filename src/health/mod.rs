//! Health check indicators, readiness/liveness reports, and module for `vanta`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Health status of an indicator or overall application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    /// Component is healthy.
    Up,
    /// Component is degraded or unhealthy.
    Down,
}

/// Result of a single [`HealthIndicator`] check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckResult {
    /// Status of the indicator.
    pub status: HealthStatus,
    /// Optional diagnostic message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl HealthCheckResult {
    /// Creates an [`HealthStatus::Up`] result.
    pub fn up() -> Self {
        Self {
            status: HealthStatus::Up,
            message: None,
        }
    }

    /// Creates an [`HealthStatus::Down`] result with a message.
    pub fn down(message: impl Into<String>) -> Self {
        Self {
            status: HealthStatus::Down,
            message: Some(message.into()),
        }
    }
}

/// Aggregated health report across all registered indicators.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthReport {
    /// Overall status (`Up` only if all indicators are `Up`).
    pub status: HealthStatus,
    /// Per-indicator results.
    pub details: BTreeMap<String, HealthCheckResult>,
}

/// Async health indicator trait.
pub trait HealthIndicator: Send + Sync + 'static {
    /// Indicator name shown in [`HealthReport::details`].
    fn name(&self) -> &'static str;

    /// Executes the health check.
    fn check(&self) -> BoxFuture<'_, HealthCheckResult>;
}

/// Injectable health service managing registered [`HealthIndicator`]s.
#[derive(Default)]
pub struct HealthService {
    indicators: RwLock<Vec<Arc<dyn HealthIndicator>>>,
}

impl std::fmt::Debug for HealthService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HealthService").finish_non_exhaustive()
    }
}

impl HealthService {
    /// Creates an empty [`HealthService`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a [`HealthIndicator`].
    pub async fn register(&self, indicator: Arc<dyn HealthIndicator>) {
        self.indicators.write().await.push(indicator);
    }

    /// Runs all registered indicators and returns an aggregated [`HealthReport`].
    pub async fn check_all(&self) -> HealthReport {
        let list = self.indicators.read().await.clone();
        let mut details = BTreeMap::new();
        let mut overall = HealthStatus::Up;

        for indicator in list {
            let res = indicator.check().await;
            if res.status == HealthStatus::Down {
                overall = HealthStatus::Down;
            }
            details.insert(indicator.name().to_string(), res);
        }

        HealthReport {
            status: overall,
            details,
        }
    }
}

impl Injectable for HealthService {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`HealthService`] as a global provider.
pub struct HealthModule;

impl VantaModule for HealthModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<HealthService>()
            .export::<HealthService>()
            .build()
    }
}
