//! Object and file storage abstractions for `vanta` (in-memory and local filesystem).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::config::ConfigService;
use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Errors returned by storage backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    /// Requested object key was not found.
    NotFound(String),
    /// Underlying I/O or backend error.
    Io(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(key) => write!(f, "storage object not found: `{key}`"),
            Self::Io(msg) => write!(f, "storage I/O error: {msg}"),
        }
    }
}

impl std::error::Error for StorageError {}

/// Metadata for a stored object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMetadata {
    /// Object key.
    pub key: String,
    /// Size in bytes.
    pub size: usize,
    /// Optional MIME content type.
    pub content_type: Option<String>,
}

/// Storage configuration.
#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// Optional root directory for local filesystem storage. If `None`, uses in-memory storage.
    pub local_root: Option<PathBuf>,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self { local_root: None }
    }
}

impl StorageConfig {
    /// Loads [`StorageConfig`] from [`ConfigService`] (`STORAGE_LOCAL_ROOT`).
    pub fn from_config(config: &ConfigService) -> Self {
        Self {
            local_root: config.get("STORAGE_LOCAL_ROOT").map(PathBuf::from),
        }
    }
}

/// Async object storage backend trait.
pub trait StorageBackend: Send + Sync + 'static {
    /// Stores `bytes` at `key`.
    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        content_type: Option<String>,
    ) -> Pin<Box<dyn Future<Output = Result<ObjectMetadata, StorageError>> + Send + 'a>>;

    /// Retrieves the bytes stored at `key`.
    fn get<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, StorageError>> + Send + 'a>>;

    /// Deletes `key`.
    fn delete<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>>;

    /// Checks whether `key` exists.
    fn exists<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>>;
}

/// In-memory [`StorageBackend`] implementation.
#[derive(Debug, Default)]
pub struct MemoryStorageBackend {
    objects: RwLock<HashMap<String, (Vec<u8>, Option<String>)>>,
}

impl MemoryStorageBackend {
    /// Creates an empty in-memory storage backend.
    pub fn new() -> Self {
        Self::default()
    }
}

impl StorageBackend for MemoryStorageBackend {
    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        content_type: Option<String>,
    ) -> Pin<Box<dyn Future<Output = Result<ObjectMetadata, StorageError>> + Send + 'a>> {
        Box::pin(async move {
            let size = bytes.len();
            self.objects
                .write()
                .await
                .insert(key.to_string(), (bytes, content_type.clone()));
            Ok(ObjectMetadata {
                key: key.to_string(),
                size,
                content_type,
            })
        })
    }

    fn get<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, StorageError>> + Send + 'a>> {
        Box::pin(async move {
            self.objects
                .read()
                .await
                .get(key)
                .map(|(b, _)| b.clone())
                .ok_or_else(|| StorageError::NotFound(key.to_string()))
        })
    }

    fn delete<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>> {
        Box::pin(async move { Ok(self.objects.write().await.remove(key).is_some()) })
    }

    fn exists<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>> {
        Box::pin(async move { Ok(self.objects.read().await.contains_key(key)) })
    }
}

/// Local filesystem [`StorageBackend`] implementation.
#[derive(Debug, Clone)]
pub struct LocalStorageBackend {
    root: PathBuf,
}

impl LocalStorageBackend {
    /// Creates a local storage backend rooted at `root`.
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    fn resolve(&self, key: &str) -> PathBuf {
        let sanitized = key.trim_start_matches(['/', '\\']);
        self.root.join(sanitized)
    }
}

impl StorageBackend for LocalStorageBackend {
    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: Vec<u8>,
        content_type: Option<String>,
    ) -> Pin<Box<dyn Future<Output = Result<ObjectMetadata, StorageError>> + Send + 'a>> {
        Box::pin(async move {
            let path = self.resolve(key);
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| StorageError::Io(e.to_string()))?;
            }
            let size = bytes.len();
            tokio::fs::write(&path, bytes)
                .await
                .map_err(|e| StorageError::Io(e.to_string()))?;
            Ok(ObjectMetadata {
                key: key.to_string(),
                size,
                content_type,
            })
        })
    }

    fn get<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, StorageError>> + Send + 'a>> {
        Box::pin(async move {
            let path = self.resolve(key);
            tokio::fs::read(&path).await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    StorageError::NotFound(key.to_string())
                } else {
                    StorageError::Io(e.to_string())
                }
            })
        })
    }

    fn delete<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>> {
        Box::pin(async move {
            let path = self.resolve(key);
            match tokio::fs::remove_file(&path).await {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(StorageError::Io(e.to_string())),
            }
        })
    }

    fn exists<'a>(
        &'a self,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, StorageError>> + Send + 'a>> {
        Box::pin(async move { Ok(tokio::fs::try_exists(self.resolve(key)).await.unwrap_or(false)) })
    }
}

/// Injectable storage service delegating to a [`StorageBackend`].
pub struct StorageService {
    backend: Arc<dyn StorageBackend>,
}

impl StorageService {
    /// Creates a [`StorageService`] wrapping `backend`.
    pub fn new(backend: Arc<dyn StorageBackend>) -> Self {
        Self { backend }
    }

    /// Creates an in-memory [`StorageService`].
    pub fn in_memory() -> Self {
        Self::new(Arc::new(MemoryStorageBackend::new()))
    }

    /// Stores `bytes` at `key`.
    pub async fn put(
        &self,
        key: &str,
        bytes: impl Into<Vec<u8>>,
        content_type: Option<String>,
    ) -> Result<ObjectMetadata, StorageError> {
        self.backend.put(key, bytes.into(), content_type).await
    }

    /// Retrieves `key`.
    pub async fn get(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        self.backend.get(key).await
    }

    /// Deletes `key`.
    pub async fn delete(&self, key: &str) -> Result<bool, StorageError> {
        self.backend.delete(key).await
    }

    /// Checks whether `key` exists.
    pub async fn exists(&self, key: &str) -> Result<bool, StorageError> {
        self.backend.exists(key).await
    }
}

impl Injectable for StorageService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let config = match module_ref.resolve::<ConfigService>(context_id).await.ok() {
                Some(cfg) => StorageConfig::from_config(&cfg),
                None => StorageConfig::default(),
            };
            let backend: Arc<dyn StorageBackend> = match config.local_root {
                Some(root) => Arc::new(LocalStorageBackend::new(root)),
                None => Arc::new(MemoryStorageBackend::new()),
            };
            Ok(Self::new(backend))
        })
    }
}

/// Module that registers [`StorageService`].
pub struct StorageModule;

impl VantaModule for StorageModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<StorageService>()
            .export::<StorageService>()
            .build()
    }
}
