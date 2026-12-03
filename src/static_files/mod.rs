//! Static file serving configuration and helpers for `vanta`.

use std::path::{Path, PathBuf};

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Configuration for serving static files.
#[derive(Debug, Clone)]
pub struct StaticFilesConfig {
    /// Root directory on disk.
    pub root: PathBuf,
    /// Optional index filename (defaults to `"index.html"`).
    pub index: Option<String>,
}

impl Default for StaticFilesConfig {
    fn default() -> Self {
        Self {
            root: PathBuf::from("public"),
            index: Some("index.html".to_string()),
        }
    }
}

impl StaticFilesConfig {
    /// Loads [`StaticFilesConfig`] from [`ConfigService`] (`STATIC_ROOT`).
    pub fn from_config(config: &ConfigService) -> Self {
        let mut cfg = Self::default();
        if let Some(root) = config.get("STATIC_ROOT") {
            cfg.root = PathBuf::from(root);
        }
        cfg
    }
}

/// Injectable static file service resolving safe paths and MIME types.
#[derive(Debug, Clone)]
pub struct StaticFilesService {
    config: StaticFilesConfig,
}

impl StaticFilesService {
    /// Creates a new [`StaticFilesService`].
    pub fn new(config: StaticFilesConfig) -> Self {
        Self { config }
    }

    /// Resolves a relative request path safely under `config.root`, rejecting `..` traversal.
    pub fn resolve_path(&self, req_path: &str) -> Option<PathBuf> {
        let trimmed = req_path.trim_start_matches(['/', '\\']);
        let rel = Path::new(trimmed);
        for component in rel.components() {
            if matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::RootDir
            ) {
                return None;
            }
        }
        let mut full = self.config.root.join(rel);
        if full.is_dir()
            && let Some(index) = &self.config.index
        {
            full = full.join(index);
        }
        Some(full)
    }

    /// Reads the file at `req_path` if it exists and is safe.
    pub async fn read_file(&self, req_path: &str) -> std::io::Result<Vec<u8>> {
        let path = self.resolve_path(req_path).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid static path")
        })?;
        tokio::fs::read(path).await
    }

    /// Infers a basic MIME content type from a file extension.
    pub fn mime_type(path: &Path) -> &'static str {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "html" | "htm" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" | "mjs" => "application/javascript; charset=utf-8",
            "json" => "application/json",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "svg" => "image/svg+xml",
            "txt" => "text/plain; charset=utf-8",
            _ => "application/octet-stream",
        }
    }
}

impl Injectable for StaticFilesService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => StaticFilesConfig::from_config(&cfg),
                None => StaticFilesConfig::default(),
            };
            Ok(Self::new(config))
        })
    }
}

/// Module that registers [`StaticFilesService`] as a global provider.
pub struct StaticFilesModule;

impl VantaModule for StaticFilesModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<StaticFilesService>()
            .export::<StaticFilesService>()
            .build()
    }
}
