use crate::{
    di::Injectable,
    error::HttpException,
    lifecycle::BoxFuture,
    pipeline::{
        CanActivate, EnhancerEntry, ExceptionFilter, MetadataMap, PipeTransform, VantaInterceptor,
    },
    router::context::{FromRouteContext, IntoRouteResult, RouteContext},
    validation::ValidationSchema,
};
use axum::response::Response;
use serde_json::Value;
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    sync::Arc,
};

/// Contract for an HTTP controller declaring routes and controller-scoped enhancers.
pub trait Controller: Send + Sync + 'static {
    fn prefix() -> &'static str {
        "/"
    }

    fn version() -> Option<&'static str> {
        None
    }

    fn metadata() -> MetadataMap {
        HashMap::new()
    }

    fn guards() -> Vec<Arc<dyn CanActivate>> {
        Vec::new()
    }

    fn guard_entries() -> Vec<EnhancerEntry<dyn CanActivate>> {
        Self::guards()
            .into_iter()
            .map(EnhancerEntry::Instance)
            .collect()
    }

    fn interceptors() -> Vec<Arc<dyn VantaInterceptor>> {
        Vec::new()
    }

    fn interceptor_entries() -> Vec<EnhancerEntry<dyn VantaInterceptor>> {
        Self::interceptors()
            .into_iter()
            .map(EnhancerEntry::Instance)
            .collect()
    }

    fn pipes() -> Vec<Arc<dyn PipeTransform>> {
        Vec::new()
    }

    fn pipe_entries() -> Vec<EnhancerEntry<dyn PipeTransform>> {
        Self::pipes()
            .into_iter()
            .map(EnhancerEntry::Instance)
            .collect()
    }

    fn filters() -> Vec<Arc<dyn ExceptionFilter>> {
        Vec::new()
    }

    fn filter_entries() -> Vec<EnhancerEntry<dyn ExceptionFilter>> {
        Self::filters()
            .into_iter()
            .map(EnhancerEntry::Instance)
            .collect()
    }

    fn routes(self: Arc<Self>) -> Vec<RouteDefinition>;
}

/// HTTP methods supported by controller route definitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// Type-erased async handler function stored on a `RouteDefinition`.
pub type RouteHandlerFn =
    Arc<dyn Fn(RouteContext) -> BoxFuture<'static, Result<Response, HttpException>> + Send + Sync>;

/// Single controller endpoint definition including route-level enhancers and metadata.
#[derive(Clone)]
pub struct RouteDefinition {
    pub method: RouteMethod,
    pub path: String,
    pub handler_name: &'static str,
    pub version: Option<String>,
    pub metadata: MetadataMap,
    pub guards: Vec<EnhancerEntry<dyn CanActivate>>,
    pub interceptors: Vec<EnhancerEntry<dyn VantaInterceptor>>,
    pub pipes: Vec<EnhancerEntry<dyn PipeTransform>>,
    pub filters: Vec<EnhancerEntry<dyn ExceptionFilter>>,
    pub body_schema: Option<ValidationSchema>,
    pub handler: RouteHandlerFn,
}

impl RouteDefinition {
    pub fn new<F, Fut>(
        method: RouteMethod,
        path: impl Into<String>,
        handler_name: &'static str,
        handler: F,
    ) -> Self
    where
        F: Fn(RouteContext) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Response, HttpException>> + Send + 'static,
    {
        Self {
            method,
            path: path.into(),
            handler_name,
            version: None,
            metadata: HashMap::new(),
            guards: Vec::new(),
            interceptors: Vec::new(),
            pipes: Vec::new(),
            filters: Vec::new(),
            body_schema: None,
            handler: Arc::new(move |ctx| Box::pin(handler(ctx))),
        }
    }

    /// Creates a route using typed `FromRouteContext` extractors (`Body<T>`, `Param<T>`, `Query<T>`, `ReqInject<T>`).
    pub fn typed<E, R, F, Fut>(
        method: RouteMethod,
        path: impl Into<String>,
        handler_name: &'static str,
        handler: F,
    ) -> Self
    where
        E: FromRouteContext + 'static,
        R: IntoRouteResult,
        F: Fn(E) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = R> + Send + 'static,
    {
        let handler = Arc::new(handler);
        Self::new(method, path, handler_name, move |mut ctx| {
            let handler = handler.clone();
            async move {
                let extracted = E::from_route_context(&mut ctx).await?;
                handler(extracted).await.into_route_result()
            }
        })
    }

    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_metadata(mut self, key: impl Into<String>, value: Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    pub fn with_body_schema(mut self, schema: Option<ValidationSchema>) -> Self {
        self.body_schema = schema;
        self
    }

    pub fn use_guard(mut self, guard: impl CanActivate + 'static) -> Self {
        self.guards.push(EnhancerEntry::Instance(Arc::new(guard)));
        self
    }

    pub fn use_guard_provider<G: Injectable + CanActivate>(mut self) -> Self {
        self.guards
            .push(EnhancerEntry::from_provider::<G>(|inst| inst));
        self
    }

    pub fn use_guards(mut self, guards: impl IntoIterator<Item = Arc<dyn CanActivate>>) -> Self {
        self.guards
            .extend(guards.into_iter().map(EnhancerEntry::Instance));
        self
    }

    pub fn use_interceptor(mut self, interceptor: impl VantaInterceptor + 'static) -> Self {
        self.interceptors
            .push(EnhancerEntry::Instance(Arc::new(interceptor)));
        self
    }

    pub fn use_interceptor_provider<I: Injectable + VantaInterceptor>(mut self) -> Self {
        self.interceptors
            .push(EnhancerEntry::from_provider::<I>(|inst| inst));
        self
    }

    pub fn use_interceptors(
        mut self,
        interceptors: impl IntoIterator<Item = Arc<dyn VantaInterceptor>>,
    ) -> Self {
        self.interceptors
            .extend(interceptors.into_iter().map(EnhancerEntry::Instance));
        self
    }

    pub fn use_pipe(mut self, pipe: impl PipeTransform + 'static) -> Self {
        self.pipes.push(EnhancerEntry::Instance(Arc::new(pipe)));
        self
    }

    pub fn use_pipe_provider<P: Injectable + PipeTransform>(mut self) -> Self {
        self.pipes
            .push(EnhancerEntry::from_provider::<P>(|inst| inst));
        self
    }

    pub fn use_pipes(mut self, pipes: impl IntoIterator<Item = Arc<dyn PipeTransform>>) -> Self {
        self.pipes
            .extend(pipes.into_iter().map(EnhancerEntry::Instance));
        self
    }

    pub fn use_filter(mut self, filter: impl ExceptionFilter + 'static) -> Self {
        self.filters.push(EnhancerEntry::Instance(Arc::new(filter)));
        self
    }

    pub fn use_filter_provider<F: Injectable + ExceptionFilter>(mut self) -> Self {
        self.filters
            .push(EnhancerEntry::from_provider::<F>(|inst| inst));
        self
    }

    pub fn use_filters(
        mut self,
        filters: impl IntoIterator<Item = Arc<dyn ExceptionFilter>>,
    ) -> Self {
        self.filters
            .extend(filters.into_iter().map(EnhancerEntry::Instance));
        self
    }
}

/// Metadata and route builder for a controller registered in a `Module`.
#[derive(Clone)]
pub struct ControllerRegistration {
    pub type_id: TypeId,
    pub name: &'static str,
    pub prefix: String,
    pub version: Option<String>,
    pub metadata: MetadataMap,
    pub guards: Vec<EnhancerEntry<dyn CanActivate>>,
    pub interceptors: Vec<EnhancerEntry<dyn VantaInterceptor>>,
    pub pipes: Vec<EnhancerEntry<dyn PipeTransform>>,
    pub filters: Vec<EnhancerEntry<dyn ExceptionFilter>>,
    pub build_routes: Arc<dyn Fn(Arc<dyn Any + Send + Sync>) -> Vec<RouteDefinition> + Send + Sync>,
}
