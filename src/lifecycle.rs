use crate::error::CoreError;
use std::{future::Future, pin::Pin};

/// Heap-allocated, `Send` future alias used across core async traits.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Lifecycle hook invoked once a host module's dependencies are resolved.
pub trait OnModuleInit: Send + Sync {
    fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>>;
}

/// Lifecycle hook invoked once all modules are initialized and before listening starts.
pub trait OnApplicationBootstrap: Send + Sync {
    fn on_application_bootstrap(&self) -> BoxFuture<'_, Result<(), CoreError>>;
}

/// Lifecycle hook invoked when a shutdown signal is received and modules begin tearing down.
pub trait OnModuleDestroy: Send + Sync {
    fn on_module_destroy(&self) -> BoxFuture<'_, Result<(), CoreError>>;
}

/// Lifecycle hook invoked before `on_application_shutdown` during graceful shutdown.
pub trait BeforeApplicationShutdown: Send + Sync {
    fn before_application_shutdown(
        &self,
        signal: Option<&str>,
    ) -> BoxFuture<'_, Result<(), CoreError>>;
}

/// Lifecycle hook invoked after connections drain during graceful shutdown.
pub trait OnApplicationShutdown: Send + Sync {
    fn on_application_shutdown(&self, signal: Option<&str>)
    -> BoxFuture<'_, Result<(), CoreError>>;
}
