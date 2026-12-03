use crate::{
    di::Injectable, lifecycle::BoxFuture, pipeline::EnhancerEntry, router::controller::Controller,
};
use axum::{extract::Request, http::Method, response::Response};
use std::sync::Arc;

/// Continuation passed to `VantaMiddleware::use_middleware`.
pub struct MiddlewareNext {
    inner: axum::middleware::Next,
}

impl MiddlewareNext {
    pub fn new(inner: axum::middleware::Next) -> Self {
        Self { inner }
    }

    pub async fn run(self, req: Request) -> Response {
        self.inner.run(req).await
    }
}

/// Middleware contract running before route guards/interceptors.
pub trait VantaMiddleware: Send + Sync {
    fn use_middleware(&self, req: Request, next: MiddlewareNext) -> BoxFuture<'_, Response>;
}

/// Pattern describing a route or route prefix targeted by middleware.
#[derive(Clone)]
pub struct MiddlewareRoute {
    pub path: String,
    pub method: Option<Method>,
}

impl MiddlewareRoute {
    pub fn path(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            method: None,
        }
    }

    pub fn with_method(path: impl Into<String>, method: Method) -> Self {
        Self {
            path: path.into(),
            method: Some(method),
        }
    }
}

impl From<&str> for MiddlewareRoute {
    fn from(path: &str) -> Self {
        Self::path(path)
    }
}

impl From<String> for MiddlewareRoute {
    fn from(path: String) -> Self {
        Self::path(path)
    }
}

/// Either a pre-built middleware instance or a DI-resolved middleware factory.
pub type MiddlewareEntry = EnhancerEntry<dyn VantaMiddleware>;

/// Stored middleware binding created by `MiddlewareConsumer`.
#[derive(Clone)]
pub struct MiddlewareConfig {
    pub middlewares: Vec<MiddlewareEntry>,
    pub routes: Vec<MiddlewareRoute>,
    pub excludes: Vec<MiddlewareRoute>,
}

/// Fluent builder returned by `MiddlewareConsumer::apply`.
pub struct MiddlewareConfigProxy<'a> {
    consumer: &'a mut MiddlewareConsumer,
    middlewares: Vec<MiddlewareEntry>,
    excludes: Vec<MiddlewareRoute>,
}

impl<'a> MiddlewareConfigProxy<'a> {
    pub fn exclude<I, R>(mut self, routes: I) -> Self
    where
        I: IntoIterator<Item = R>,
        R: Into<MiddlewareRoute>,
    {
        self.excludes.extend(routes.into_iter().map(Into::into));
        self
    }

    pub fn exclude_controller<C: Controller>(mut self) -> Self {
        self.excludes.push(MiddlewareRoute::path(C::prefix()));
        self
    }

    pub fn for_routes<I, R>(self, routes: I) -> &'a mut MiddlewareConsumer
    where
        I: IntoIterator<Item = R>,
        R: Into<MiddlewareRoute>,
    {
        self.consumer.configs.push(MiddlewareConfig {
            middlewares: self.middlewares,
            routes: routes.into_iter().map(Into::into).collect(),
            excludes: self.excludes,
        });
        self.consumer
    }

    pub fn for_controller<C: Controller>(self) -> &'a mut MiddlewareConsumer {
        self.for_routes([C::prefix()])
    }
}

/// Consumer passed to `VantaModule::configure` to attach middleware to routes.
#[derive(Default)]
pub struct MiddlewareConsumer {
    pub(crate) configs: Vec<MiddlewareConfig>,
}

impl MiddlewareConsumer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches a concrete middleware instance (`consumer.apply(LoggerMiddleware)`).
    pub fn apply(
        &mut self,
        middleware: impl VantaMiddleware + 'static,
    ) -> MiddlewareConfigProxy<'_> {
        self.apply_many([Arc::new(middleware) as Arc<dyn VantaMiddleware>])
    }

    /// Attaches a DI-managed middleware resolved from the module container.
    pub fn apply_provider<M: Injectable + VantaMiddleware>(&mut self) -> MiddlewareConfigProxy<'_> {
        MiddlewareConfigProxy {
            consumer: self,
            middlewares: vec![EnhancerEntry::from_provider::<M>(|inst| inst)],
            excludes: Vec::new(),
        }
    }

    pub fn apply_many<I>(&mut self, middlewares: I) -> MiddlewareConfigProxy<'_>
    where
        I: IntoIterator<Item = Arc<dyn VantaMiddleware>>,
    {
        MiddlewareConfigProxy {
            consumer: self,
            middlewares: middlewares
                .into_iter()
                .map(MiddlewareEntry::Instance)
                .collect(),
            excludes: Vec::new(),
        }
    }

    pub fn apply_one(&mut self, middleware: Arc<dyn VantaMiddleware>) -> MiddlewareConfigProxy<'_> {
        self.apply_many([middleware])
    }

    pub fn configs(&self) -> &[MiddlewareConfig] {
        &self.configs
    }
}
