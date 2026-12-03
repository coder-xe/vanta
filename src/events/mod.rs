//! Typed async event bus and event-driven module support for `vanta`.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type ErasedHandler = Arc<dyn Fn(Arc<dyn Any + Send + Sync>) -> BoxFuture<'static, ()> + Send + Sync>;

/// Trait for typed event handlers.
pub trait EventHandler<E: Send + Sync + 'static>: Send + Sync + 'static {
    /// Handles an emitted event of type `E`.
    fn handle(&self, event: Arc<E>) -> BoxFuture<'_, ()>;
}

/// Injectable async event bus supporting typed event subscriptions and dispatch.
#[derive(Default)]
pub struct EventBus {
    handlers: RwLock<HashMap<TypeId, Vec<ErasedHandler>>>,
}

impl std::fmt::Debug for EventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventBus").finish_non_exhaustive()
    }
}

impl EventBus {
    /// Creates a new empty [`EventBus`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an async closure handler for events of type `E`.
    pub async fn subscribe<E, F, Fut>(&self, handler: F)
    where
        E: Send + Sync + 'static,
        F: Fn(Arc<E>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let handler = Arc::new(handler);
        let erased: ErasedHandler = Arc::new(move |any_event: Arc<dyn Any + Send + Sync>| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                if let Ok(typed) = any_event.downcast::<E>() {
                    handler(typed).await;
                }
            })
        });
        self.handlers
            .write()
            .await
            .entry(TypeId::of::<E>())
            .or_default()
            .push(erased);
    }

    /// Registers an [`EventHandler`] implementation for events of type `E`.
    pub async fn register_handler<E, H>(&self, handler: Arc<H>)
    where
        E: Send + Sync + 'static,
        H: EventHandler<E>,
    {
        self.subscribe::<E, _, _>(move |event| {
            let handler = Arc::clone(&handler);
            async move { handler.handle(event).await }
        })
        .await;
    }

    /// Emits an event to all registered handlers for type `E`.
    pub async fn emit<E: Send + Sync + 'static>(&self, event: E) {
        let arc_event: Arc<dyn Any + Send + Sync> = Arc::new(event);
        let list = {
            let guard = self.handlers.read().await;
            guard.get(&TypeId::of::<E>()).cloned().unwrap_or_default()
        };
        for handler in list {
            handler(Arc::clone(&arc_event)).await;
        }
    }
}

impl Injectable for EventBus {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`EventBus`] as a global provider.
pub struct EventsModule;

impl VantaModule for EventsModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<EventBus>()
            .export::<EventBus>()
            .build()
    }
}
