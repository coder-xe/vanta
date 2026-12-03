use crate::{
    di::{
        ContextId, Injectable, InstanceWrapper, LifecycleCallbacks, ModuleRef, ModuleToken,
        STATIC_CONTEXT, Scope,
    },
    error::CoreError,
    pipeline::{
        CanActivate, EnhancerEntry, ExceptionFilter, MiddlewareConfig, MiddlewareConsumer,
        PipeTransform, VantaInterceptor,
    },
    router::controller::{Controller, ControllerRegistration},
};
use std::{
    any::{Any, TypeId, type_name},
    future::Future,
    sync::Arc,
};

/// Contract for a module declaring its imports, providers, controllers, exports, and middleware.
pub trait VantaModule: 'static {
    fn register() -> ModuleDefinition;
}

/// Global enhancers provided inside a module (equivalent to `APP_GUARD`, `APP_INTERCEPTOR`, `APP_PIPE`, `APP_FILTER`).
#[derive(Clone)]
pub enum GlobalEnhancer {
    Guard(EnhancerEntry<dyn CanActivate>),
    Interceptor(EnhancerEntry<dyn VantaInterceptor>),
    Pipe(EnhancerEntry<dyn PipeTransform>),
    Filter(EnhancerEntry<dyn ExceptionFilter>),
}

/// Declarative definition of a module built via `ModuleBuilder`.
pub struct ModuleDefinition {
    pub token: ModuleToken,
    pub name: &'static str,
    pub is_global: bool,
    pub imports: Vec<ModuleDefinition>,
    pub providers: Vec<Arc<InstanceWrapper>>,
    pub exports: Vec<TypeId>,
    pub exported_modules: Vec<ModuleToken>,
    pub controllers: Vec<(Arc<InstanceWrapper>, ControllerRegistration)>,
    pub middlewares: Vec<MiddlewareConfig>,
    pub global_enhancers: Vec<GlobalEnhancer>,
}

/// Fluent builder for constructing a `ModuleDefinition` (equivalent to `#[module(...)]`).
pub struct ModuleBuilder {
    token: ModuleToken,
    name: &'static str,
    is_global: bool,
    imports: Vec<ModuleDefinition>,
    providers: Vec<Arc<InstanceWrapper>>,
    exports: Vec<TypeId>,
    exported_modules: Vec<ModuleToken>,
    controllers: Vec<(Arc<InstanceWrapper>, ControllerRegistration)>,
    middlewares: Vec<MiddlewareConfig>,
    global_enhancers: Vec<GlobalEnhancer>,
}

impl ModuleBuilder {
    fn with_token(token: ModuleToken, name: &'static str) -> Self {
        Self {
            token,
            name,
            is_global: false,
            imports: Vec::new(),
            providers: Vec::new(),
            exports: Vec::new(),
            exported_modules: Vec::new(),
            controllers: Vec::new(),
            middlewares: Vec::new(),
            global_enhancers: Vec::new(),
        }
    }

    pub fn for_module<M: 'static>() -> Self {
        Self::with_token(ModuleToken::of::<M>(), type_name::<M>())
    }

    pub fn dynamic<M: 'static>(tag: impl Into<String>) -> Self {
        Self::with_token(ModuleToken::dynamic::<M>(tag), type_name::<M>())
    }

    pub fn global(mut self) -> Self {
        self.is_global = true;
        self
    }

    pub fn import<M: VantaModule>(mut self) -> Self {
        self.imports.push(M::register());
        self
    }

    pub fn import_definition(mut self, def: ModuleDefinition) -> Self {
        self.imports.push(def);
        self
    }

    /// Registers an `Injectable` provider automatically using its `Scope`, `inject()`, and `lifecycle()`.
    pub fn provider<T: Injectable>(self) -> Self {
        self.provider_with_hooks::<T, _, _>(
            T::scope(),
            |module_ref, ctx_id| T::inject(module_ref, ctx_id),
            T::lifecycle(),
        )
    }

    pub fn singleton<T, F, Fut>(self, factory: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Fn(ModuleRef) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        self.provider_with_hooks::<T, _, _>(
            Scope::Default,
            move |module_ref, _| factory(module_ref),
            LifecycleCallbacks::default(),
        )
    }

    pub fn request_scoped<T, F, Fut>(self, factory: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Fn(ModuleRef, ContextId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        self.provider_with_hooks::<T, _, _>(Scope::Request, factory, LifecycleCallbacks::default())
    }

    pub fn transient<T, F, Fut>(self, factory: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Fn(ModuleRef, ContextId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        self.provider_with_hooks::<T, _, _>(
            Scope::Transient,
            factory,
            LifecycleCallbacks::default(),
        )
    }

    pub fn provider_with_hooks<T, F, Fut>(
        mut self,
        scope: Scope,
        factory: F,
        lifecycle: LifecycleCallbacks,
    ) -> Self
    where
        T: Send + Sync + 'static,
        F: Fn(ModuleRef, ContextId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        let factory_arc = Arc::new(factory);
        let wrapper = Arc::new(InstanceWrapper::new(
            TypeId::of::<T>(),
            type_name::<T>(),
            scope,
            Arc::new(move |module_ref, ctx_id| {
                let f = factory_arc.clone();
                Box::pin(async move {
                    let instance = f(module_ref, ctx_id).await?;
                    let arc: Arc<dyn Any + Send + Sync> = Arc::new(instance);
                    Ok(arc)
                })
            }),
            lifecycle,
        ));
        self.providers.push(wrapper);
        self
    }

    pub fn value_provider<T: Send + Sync + 'static>(mut self, value: T) -> Self {
        let wrapper = Arc::new(InstanceWrapper::from_value(
            type_name::<T>(),
            Arc::new(value),
            LifecycleCallbacks::default(),
        ));
        self.providers.push(wrapper);
        self
    }

    /// Registers a `Controller` that also implements `Injectable` without a closure factory.
    pub fn controller<C: Controller + Injectable>(self) -> Self {
        self.controller_with_hooks::<C, _, _>(
            |module_ref| C::inject(module_ref, STATIC_CONTEXT),
            C::lifecycle(),
        )
    }

    /// Registers a `Controller` with an explicit async factory closure.
    pub fn controller_factory<C, F, Fut>(self, factory: F) -> Self
    where
        C: Controller,
        F: Fn(ModuleRef) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C, CoreError>> + Send + 'static,
    {
        self.controller_with_hooks::<C, _, _>(factory, LifecycleCallbacks::default())
    }

    pub fn controller_with_hooks<C, F, Fut>(
        mut self,
        factory: F,
        lifecycle: LifecycleCallbacks,
    ) -> Self
    where
        C: Controller,
        F: Fn(ModuleRef) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C, CoreError>> + Send + 'static,
    {
        let factory_arc = Arc::new(factory);
        let wrapper = Arc::new(InstanceWrapper::new(
            TypeId::of::<C>(),
            type_name::<C>(),
            Scope::Default,
            Arc::new(move |module_ref, _| {
                let f = factory_arc.clone();
                Box::pin(async move {
                    let instance = f(module_ref).await?;
                    let arc: Arc<dyn Any + Send + Sync> = Arc::new(instance);
                    Ok(arc)
                })
            }),
            lifecycle,
        ));

        let registration = ControllerRegistration {
            type_id: TypeId::of::<C>(),
            name: type_name::<C>(),
            prefix: C::prefix().to_string(),
            version: C::version().map(str::to_string),
            metadata: C::metadata(),
            guards: C::guard_entries(),
            interceptors: C::interceptor_entries(),
            pipes: C::pipe_entries(),
            filters: C::filter_entries(),
            build_routes: Arc::new(|any| {
                let ctrl = any
                    .downcast::<C>()
                    .expect("Controller type mismatch during route exploration");
                ctrl.routes()
            }),
        };

        self.controllers.push((wrapper, registration));
        self
    }

    pub fn export<T: 'static>(mut self) -> Self {
        self.exports.push(TypeId::of::<T>());
        self
    }

    pub fn export_module<M: 'static>(mut self) -> Self {
        self.exported_modules.push(ModuleToken::of::<M>());
        self
    }

    pub fn use_global_guard(mut self, guard: impl CanActivate + 'static) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Guard(EnhancerEntry::Instance(Arc::new(
                guard,
            ))));
        self
    }

    pub fn use_global_guard_provider<G: Injectable + CanActivate>(mut self) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Guard(EnhancerEntry::from_provider::<G>(
                |inst| inst,
            )));
        self
    }

    pub fn use_global_interceptor(mut self, interceptor: impl VantaInterceptor + 'static) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Interceptor(EnhancerEntry::Instance(
                Arc::new(interceptor),
            )));
        self
    }

    pub fn use_global_interceptor_provider<I: Injectable + VantaInterceptor>(mut self) -> Self {
        self.global_enhancers.push(GlobalEnhancer::Interceptor(
            EnhancerEntry::from_provider::<I>(|inst| inst),
        ));
        self
    }

    pub fn use_global_pipe(mut self, pipe: impl PipeTransform + 'static) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Pipe(EnhancerEntry::Instance(Arc::new(
                pipe,
            ))));
        self
    }

    pub fn use_global_pipe_provider<P: Injectable + PipeTransform>(mut self) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Pipe(EnhancerEntry::from_provider::<P>(
                |inst| inst,
            )));
        self
    }

    pub fn use_global_filter(mut self, filter: impl ExceptionFilter + 'static) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Filter(EnhancerEntry::Instance(Arc::new(
                filter,
            ))));
        self
    }

    pub fn use_global_filter_provider<F: Injectable + ExceptionFilter>(mut self) -> Self {
        self.global_enhancers
            .push(GlobalEnhancer::Filter(EnhancerEntry::from_provider::<F>(
                |inst| inst,
            )));
        self
    }

    pub fn configure_middleware<F>(mut self, configure: F) -> Self
    where
        F: FnOnce(&mut MiddlewareConsumer),
    {
        let mut consumer = MiddlewareConsumer::new();
        configure(&mut consumer);
        self.middlewares.extend(consumer.configs);
        self
    }

    pub fn build(self) -> ModuleDefinition {
        ModuleDefinition {
            token: self.token,
            name: self.name,
            is_global: self.is_global,
            imports: self.imports,
            providers: self.providers,
            exports: self.exports,
            exported_modules: self.exported_modules,
            controllers: self.controllers,
            middlewares: self.middlewares,
            global_enhancers: self.global_enhancers,
        }
    }
}
