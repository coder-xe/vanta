//! Background task scheduling (interval and periodic jobs) for `vanta`.

use std::future::Future;
use std::time::Duration;

use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Injectable scheduler service for managing background interval tasks.
#[derive(Default)]
pub struct SchedulerService {
    handles: RwLock<Vec<(String, JoinHandle<()>)>>,
}

impl std::fmt::Debug for SchedulerService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchedulerService").finish_non_exhaustive()
    }
}

impl SchedulerService {
    /// Creates a new [`SchedulerService`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawns a repeating background task running every `interval`.
    pub async fn schedule_interval<F, Fut>(
        &self,
        name: impl Into<String>,
        interval: Duration,
        task: F,
    ) where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let name = name.into();
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            loop {
                ticker.tick().await;
                task().await;
            }
        });
        self.handles.write().await.push((name, handle));
    }

    /// Returns the number of scheduled tasks.
    pub async fn task_count(&self) -> usize {
        self.handles.read().await.len()
    }

    /// Aborts all scheduled tasks.
    pub async fn shutdown(&self) {
        let mut guard = self.handles.write().await;
        for (_, handle) in guard.drain(..) {
            handle.abort();
        }
    }
}

impl Injectable for SchedulerService {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`SchedulerService`] as a global provider.
pub struct ScheduleModule;

impl VantaModule for ScheduleModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<SchedulerService>()
            .export::<SchedulerService>()
            .build()
    }
}
