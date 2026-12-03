//! Resilience primitives (circuit breaker and retry policy) for `vanta`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::RwLock;

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

/// Circuit breaker state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    /// Normal operation; calls pass through.
    Closed,
    /// Failing fast; calls are rejected until `reset_timeout` elapses.
    Open,
    /// Trial state allowing a probe call.
    HalfOpen,
}

/// Circuit breaker protecting downstream calls.
#[derive(Debug)]
pub struct CircuitBreaker {
    failure_threshold: u32,
    reset_timeout: Duration,
    failures: AtomicU32,
    opened_at: RwLock<Option<Instant>>,
}

impl CircuitBreaker {
    /// Creates a new [`CircuitBreaker`].
    pub fn new(failure_threshold: u32, reset_timeout: Duration) -> Self {
        Self {
            failure_threshold: failure_threshold.max(1),
            reset_timeout,
            failures: AtomicU32::new(0),
            opened_at: RwLock::new(None),
        }
    }

    /// Returns the current [`CircuitState`].
    pub async fn state(&self) -> CircuitState {
        let opened = *self.opened_at.read().await;
        match opened {
            None => CircuitState::Closed,
            Some(at) if at.elapsed() >= self.reset_timeout => CircuitState::HalfOpen,
            Some(_) => CircuitState::Open,
        }
    }

    /// Records a successful call, closing the circuit.
    pub async fn record_success(&self) {
        self.failures.store(0, Ordering::Relaxed);
        *self.opened_at.write().await = None;
    }

    /// Records a failed call, opening the circuit if `failure_threshold` is reached.
    pub async fn record_failure(&self) {
        let count = self.failures.fetch_add(1, Ordering::Relaxed) + 1;
        if count >= self.failure_threshold {
            *self.opened_at.write().await = Some(Instant::now());
        }
    }
}

/// Injectable resilience service providing a default [`CircuitBreaker`].
#[derive(Debug)]
pub struct ResilienceService {
    default_breaker: CircuitBreaker,
}

impl Default for ResilienceService {
    fn default() -> Self {
        Self {
            default_breaker: CircuitBreaker::new(5, Duration::from_secs(30)),
        }
    }
}

impl ResilienceService {
    /// Creates a new [`ResilienceService`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the default [`CircuitBreaker`].
    pub fn breaker(&self) -> &CircuitBreaker {
        &self.default_breaker
    }
}

impl Injectable for ResilienceService {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`ResilienceService`] as a global provider.
pub struct ResilienceModule;

impl VantaModule for ResilienceModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<ResilienceService>()
            .export::<ResilienceService>()
            .build()
    }
}
