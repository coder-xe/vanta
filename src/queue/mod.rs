//! Background job queue with retries and dead-letter tracking for `vanta`.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::RwLock;

use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type ErasedJobHandler = Arc<dyn Fn(Job) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// Retry policy for queued jobs.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    /// Maximum number of attempts before moving to the dead-letter queue.
    pub max_attempts: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { max_attempts: 3 }
    }
}

/// A queued background job.
#[derive(Debug, Clone)]
pub struct Job {
    /// Unique job identifier.
    pub id: u64,
    /// Queue/topic name.
    pub queue: String,
    /// JSON-serialized payload.
    pub payload: serde_json::Value,
    /// Number of attempts executed so far.
    pub attempts: u32,
    /// Maximum allowed attempts.
    pub max_attempts: u32,
}

/// Injectable background job queue service.
#[derive(Default)]
pub struct QueueService {
    next_id: AtomicU64,
    pending: RwLock<VecDeque<Job>>,
    dead_letter: RwLock<Vec<Job>>,
    handlers: RwLock<HashMap<String, ErasedJobHandler>>,
}

impl std::fmt::Debug for QueueService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueService").finish_non_exhaustive()
    }
}

impl QueueService {
    /// Creates a new [`QueueService`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a handler for `queue`.
    pub async fn register_handler<F, Fut>(&self, queue: impl Into<String>, handler: F)
    where
        F: Fn(Job) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        let handler = Arc::new(handler);
        let erased: ErasedJobHandler = Arc::new(move |job| {
            let handler = Arc::clone(&handler);
            Box::pin(async move { handler(job).await })
        });
        self.handlers.write().await.insert(queue.into(), erased);
    }

    /// Enqueues a new job onto `queue` with `payload`.
    pub async fn enqueue(
        &self,
        queue: impl Into<String>,
        payload: serde_json::Value,
        retry: RetryPolicy,
    ) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let job = Job {
            id,
            queue: queue.into(),
            payload,
            attempts: 0,
            max_attempts: retry.max_attempts.max(1),
        };
        self.pending.write().await.push_back(job);
        id
    }

    /// Processes the next pending job, returning `true` if a job was processed.
    pub async fn process_next(&self) -> bool {
        let Some(mut job) = self.pending.write().await.pop_front() else {
            return false;
        };
        let handler = self.handlers.read().await.get(&job.queue).cloned();
        job.attempts += 1;

        let result = match handler {
            Some(h) => h(job.clone()).await,
            None => Err(format!("no handler registered for queue `{}`", job.queue)),
        };

        if result.is_err() {
            if job.attempts < job.max_attempts {
                self.pending.write().await.push_back(job);
            } else {
                self.dead_letter.write().await.push(job);
            }
        }
        true
    }

    /// Returns the number of pending jobs.
    pub async fn pending_len(&self) -> usize {
        self.pending.read().await.len()
    }

    /// Returns a snapshot of dead-lettered jobs.
    pub async fn dead_letters(&self) -> Vec<Job> {
        self.dead_letter.read().await.clone()
    }
}

impl Injectable for QueueService {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`QueueService`] as a global provider.
pub struct QueueModule;

impl VantaModule for QueueModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<QueueService>()
            .export::<QueueService>()
            .build()
    }
}
