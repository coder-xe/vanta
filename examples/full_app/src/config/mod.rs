use std::sync::Arc;
use vanta::config::{Config, ConfigService};
use vanta::prelude::*;

/// Typed application configuration loaded from environment variables / `.env`.
#[vanta::config(prefix = "APP")]
#[derive(Debug, Clone)]
pub struct AppConfig {
    #[config(default = "vanta-full-example")]
    pub name: String,
    #[config(default = 3000u16)]
    pub port: u16,
    #[config(default = "development")]
    pub env: String,
}

/// Injectable settings holder exposing resolved [`AppConfig`] to other modules.
#[derive(Injectable, Clone)]
pub struct AppSettings {
    #[inject(default)]
    pub app_name: String,
    config_service: Arc<ConfigService>,
}

impl AppSettings {
    pub fn load(&self) -> Result<AppConfig, vanta::config::ConfigError> {
        AppConfig::from_env(&self.config_service)
    }

    pub fn config_service(&self) -> &ConfigService {
        &self.config_service
    }
}
