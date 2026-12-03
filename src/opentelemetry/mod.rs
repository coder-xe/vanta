//! OpenTelemetry configuration and lightweight tracing/metrics service for `vanta`.

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// OpenTelemetry exporter and service configuration.
#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    /// Logical service name (`OTEL_SERVICE_NAME`).
    pub service_name: String,
    /// Optional OTLP collector endpoint (`OTEL_EXPORTER_OTLP_ENDPOINT`).
    pub otlp_endpoint: Option<String>,
    /// Whether telemetry export is enabled (`OTEL_ENABLED`).
    pub enabled: bool,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            service_name: "vanta-app".to_string(),
            otlp_endpoint: None,
            enabled: false,
        }
    }
}

impl TelemetryConfig {
    /// Loads [`TelemetryConfig`] from [`ConfigService`].
    pub fn from_config(config: &ConfigService) -> Self {
        Self {
            service_name: config.get_or("OTEL_SERVICE_NAME", "vanta-app"),
            otlp_endpoint: config.get("OTEL_EXPORTER_OTLP_ENDPOINT"),
            enabled: config.get_optional::<bool>("OTEL_ENABLED").ok().flatten().unwrap_or(false),
        }
    }
}

/// Injectable OpenTelemetry service.
#[derive(Debug, Clone)]
pub struct TelemetryService {
    config: TelemetryConfig,
}

impl TelemetryService {
    /// Creates a new [`TelemetryService`].
    pub fn new(config: TelemetryConfig) -> Self {
        Self { config }
    }

    /// Returns the active [`TelemetryConfig`].
    pub fn config(&self) -> &TelemetryConfig {
        &self.config
    }

    /// Returns `true` if telemetry export is enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }
}

impl Injectable for TelemetryService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => TelemetryConfig::from_config(&cfg),
                None => TelemetryConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Module that registers [`TelemetryService`] as a global provider.
pub struct TelemetryModule;

impl VantaModule for TelemetryModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<TelemetryService>()
            .export::<TelemetryService>()
            .build()
    }
}
