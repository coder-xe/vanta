use crate::{
    di::{
        injectable::ModuleRef,
        scope::{ContextId, Scope},
    },
    error::CoreError,
    lifecycle::{
        BeforeApplicationShutdown, BoxFuture, OnApplicationBootstrap, OnApplicationShutdown,
        OnModuleDestroy, OnModuleInit,
    },
};
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    sync::{Arc, RwLock},
};

/// Async factory invoked by `Injector` to construct a provider or controller instance.
pub type ProviderFactory = Arc<
    dyn Fn(
            ModuleRef,
            ContextId,
        ) -> BoxFuture<'static, Result<Arc<dyn Any + Send + Sync>, CoreError>>
        + Send
        + Sync,
>;

type InitHookFn = Arc<
    dyn Fn(&Arc<dyn Any + Send + Sync>) -> BoxFuture<'static, Result<(), CoreError>> + Send + Sync,
>;
type ShutdownHookFn = Arc<
    dyn Fn(&Arc<dyn Any + Send + Sync>, Option<&str>) -> BoxFuture<'static, Result<(), CoreError>>
        + Send
        + Sync,
>;

/// Type-erased lifecycle hook dispatchers attached when registering a provider or controller.
#[derive(Clone, Default)]
pub struct LifecycleCallbacks {
    pub on_module_init: Option<InitHookFn>,
    pub on_app_bootstrap: Option<InitHookFn>,
    pub on_module_destroy: Option<InitHookFn>,
    pub before_app_shutdown: Option<ShutdownHookFn>,
    pub on_app_shutdown: Option<ShutdownHookFn>,
}

impl LifecycleCallbacks {
    pub fn with_on_module_init<T: OnModuleInit + 'static>(mut self) -> Self {
        self.on_module_init = Some(Arc::new(|any| {
            let typed = any
                .clone()
                .downcast::<T>()
                .expect("Lifecycle type mismatch in on_module_init");
            Box::pin(async move { typed.on_module_init().await })
        }));
        self
    }

    pub fn with_on_app_bootstrap<T: OnApplicationBootstrap + 'static>(mut self) -> Self {
        self.on_app_bootstrap = Some(Arc::new(|any| {
            let typed = any
                .clone()
                .downcast::<T>()
                .expect("Lifecycle type mismatch in on_app_bootstrap");
            Box::pin(async move { typed.on_application_bootstrap().await })
        }));
        self
    }

    pub fn with_on_module_destroy<T: OnModuleDestroy + 'static>(mut self) -> Self {
        self.on_module_destroy = Some(Arc::new(|any| {
            let typed = any
                .clone()
                .downcast::<T>()
                .expect("Lifecycle type mismatch in on_module_destroy");
            Box::pin(async move { typed.on_module_destroy().await })
        }));
        self
    }

    pub fn with_before_app_shutdown<T: BeforeApplicationShutdown + 'static>(mut self) -> Self {
        self.before_app_shutdown = Some(Arc::new(|any, sig| {
            let signal = sig.map(str::to_string);
            let typed = any
                .clone()
                .downcast::<T>()
                .expect("Lifecycle type mismatch in before_app_shutdown");
            Box::pin(async move { typed.before_application_shutdown(signal.as_deref()).await })
        }));
        self
    }

    pub fn with_on_app_shutdown<T: OnApplicationShutdown + 'static>(mut self) -> Self {
        self.on_app_shutdown = Some(Arc::new(|any, sig| {
            let signal = sig.map(str::to_string);
            let typed = any
                .clone()
                .downcast::<T>()
                .expect("Lifecycle type mismatch in on_app_shutdown");
            Box::pin(async move { typed.on_application_shutdown(signal.as_deref()).await })
        }));
        self
    }
}

/// Wraps a provider or controller's metadata, scope, factory, and resolved instance(s).
pub struct InstanceWrapper {
    pub type_id: TypeId,
    pub name: &'static str,
    pub scope: Scope,
    pub factory: ProviderFactory,
    pub lifecycle: LifecycleCallbacks,
    singleton: RwLock<Option<Arc<dyn Any + Send + Sync>>>,
    request_instances: RwLock<HashMap<ContextId, Arc<dyn Any + Send + Sync>>>,
}

impl InstanceWrapper {
    pub fn new(
        type_id: TypeId,
        name: &'static str,
        scope: Scope,
        factory: ProviderFactory,
        lifecycle: LifecycleCallbacks,
    ) -> Self {
        Self {
            type_id,
            name,
            scope,
            factory,
            lifecycle,
            singleton: RwLock::new(None),
            request_instances: RwLock::new(HashMap::new()),
        }
    }

    pub fn from_value<T: Send + Sync + 'static>(
        name: &'static str,
        value: Arc<T>,
        lifecycle: LifecycleCallbacks,
    ) -> Self {
        let any_val: Arc<dyn Any + Send + Sync> = value;
        let cloned = any_val.clone();
        Self {
            type_id: TypeId::of::<T>(),
            name,
            scope: Scope::Default,
            factory: Arc::new(move |_, _| {
                let c = cloned.clone();
                Box::pin(async move { Ok(c) })
            }),
            lifecycle,
            singleton: RwLock::new(Some(any_val)),
            request_instances: RwLock::new(HashMap::new()),
        }
    }

    pub fn is_dependency_tree_static(&self) -> bool {
        self.scope == Scope::Default
    }

    pub fn get_static_instance(&self) -> Option<Arc<dyn Any + Send + Sync>> {
        self.singleton.read().unwrap().clone()
    }

    pub fn set_static_instance(&self, instance: Arc<dyn Any + Send + Sync>) {
        *self.singleton.write().unwrap() = Some(instance);
    }

    pub fn get_request_instance(
        &self,
        context_id: ContextId,
    ) -> Option<Arc<dyn Any + Send + Sync>> {
        self.request_instances
            .read()
            .unwrap()
            .get(&context_id)
            .cloned()
    }

    pub fn set_request_instance(
        &self,
        context_id: ContextId,
        instance: Arc<dyn Any + Send + Sync>,
    ) {
        self.request_instances
            .write()
            .unwrap()
            .insert(context_id, instance);
    }

    pub fn clear_request_instance(&self, context_id: ContextId) {
        self.request_instances.write().unwrap().remove(&context_id);
    }

    async fn run_init_hook(&self, hook: &Option<InitHookFn>) -> Result<(), CoreError> {
        if let (Some(cb), Some(inst)) = (hook, self.get_static_instance()) {
            cb(&inst).await?;
        }
        Ok(())
    }

    async fn run_shutdown_hook(
        &self,
        hook: &Option<ShutdownHookFn>,
        signal: Option<&str>,
    ) -> Result<(), CoreError> {
        if let (Some(cb), Some(inst)) = (hook, self.get_static_instance()) {
            cb(&inst, signal).await?;
        }
        Ok(())
    }

    pub async fn run_on_module_init(&self) -> Result<(), CoreError> {
        self.run_init_hook(&self.lifecycle.on_module_init).await
    }

    pub async fn run_on_app_bootstrap(&self) -> Result<(), CoreError> {
        self.run_init_hook(&self.lifecycle.on_app_bootstrap).await
    }

    pub async fn run_on_module_destroy(&self) -> Result<(), CoreError> {
        self.run_init_hook(&self.lifecycle.on_module_destroy).await
    }

    pub async fn run_before_app_shutdown(&self, signal: Option<&str>) -> Result<(), CoreError> {
        self.run_shutdown_hook(&self.lifecycle.before_app_shutdown, signal)
            .await
    }

    pub async fn run_on_app_shutdown(&self, signal: Option<&str>) -> Result<(), CoreError> {
        self.run_shutdown_hook(&self.lifecycle.on_app_shutdown, signal)
            .await
    }
}
