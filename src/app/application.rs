use crate::{
    app::{
        config::{CorsOptions, VersioningType},
        context::VantaApplicationContext,
    },
    di::{ContextId, ModuleToken},
    error::CoreError,
    pipeline::{
        CanActivate, ExceptionFilter, MiddlewareNext, PipeTransform, VantaInterceptor,
        VantaMiddleware,
    },
    router::RoutesResolver,
    tooling::{DependencyGraph, GraphInspector},
};
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use tokio::net::TcpListener;

/// Full HTTP application backed by an `axum::Router`.
pub struct VantaApplication {
    context: VantaApplicationContext,
    router: Option<Router>,
    shutdown_hooks_enabled: bool,
}

impl VantaApplication {
    pub fn new(context: VantaApplicationContext) -> Self {
        Self {
            context,
            router: None,
            shutdown_hooks_enabled: false,
        }
    }

    pub fn context(&self) -> &VantaApplicationContext {
        &self.context
    }

    pub fn select<M: 'static>(&self) -> Result<VantaApplicationContext, CoreError> {
        self.context.select::<M>()
    }

    pub fn select_by_token(
        &self,
        token: &ModuleToken,
        name: &str,
    ) -> Result<VantaApplicationContext, CoreError> {
        self.context.select_by_token(token, name)
    }

    pub async fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, CoreError> {
        self.context.get::<T>().await
    }

    pub async fn resolve<T: Send + Sync + 'static>(
        &self,
        context_id: ContextId,
    ) -> Result<Arc<T>, CoreError> {
        self.context.resolve::<T>(context_id).await
    }

    pub fn set_global_prefix(&self, prefix: impl Into<String>) -> &Self {
        self.context
            .container()
            .application_config()
            .set_global_prefix(prefix);
        self
    }

    pub fn set_global_prefix_with_excludes(
        &self,
        prefix: impl Into<String>,
        excludes: Vec<String>,
    ) -> &Self {
        let cfg = self.context.container().application_config();
        cfg.set_global_prefix(prefix);
        cfg.set_global_prefix_excludes(excludes);
        self
    }

    pub fn use_global_guard(&self, guard: impl CanActivate + 'static) -> &Self {
        self.use_global_guards([Arc::new(guard) as Arc<dyn CanActivate>])
    }

    pub fn use_global_guards(
        &self,
        guards: impl IntoIterator<Item = Arc<dyn CanActivate>>,
    ) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_guards(guards);
        self
    }

    pub fn use_global_interceptor(&self, interceptor: impl VantaInterceptor + 'static) -> &Self {
        self.use_global_interceptors([Arc::new(interceptor) as Arc<dyn VantaInterceptor>])
    }

    pub fn use_global_interceptors(
        &self,
        interceptors: impl IntoIterator<Item = Arc<dyn VantaInterceptor>>,
    ) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_interceptors(interceptors);
        self
    }

    pub fn use_global_pipe(&self, pipe: impl PipeTransform + 'static) -> &Self {
        self.use_global_pipes([Arc::new(pipe) as Arc<dyn PipeTransform>])
    }

    pub fn use_global_pipes(
        &self,
        pipes: impl IntoIterator<Item = Arc<dyn PipeTransform>>,
    ) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_pipes(pipes);
        self
    }

    pub fn use_global_filter(&self, filter: impl ExceptionFilter + 'static) -> &Self {
        self.use_global_filters([Arc::new(filter) as Arc<dyn ExceptionFilter>])
    }

    pub fn use_global_filters(
        &self,
        filters: impl IntoIterator<Item = Arc<dyn ExceptionFilter>>,
    ) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_filters(filters);
        self
    }

    pub fn enable_versioning(&self, options: VersioningType) -> &Self {
        self.context
            .container()
            .application_config()
            .enable_versioning(options);
        self
    }

    pub fn enable_cors(&self, options: CorsOptions) -> &Self {
        self.context
            .container()
            .application_config()
            .enable_cors(options);
        self
    }

    pub fn use_middleware(&self, middleware: impl VantaMiddleware + 'static) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_middleware(Arc::new(middleware));
        self
    }

    pub fn enable_cors_default(&self) -> &Self {
        self.enable_cors(CorsOptions::default())
    }

    pub fn inspect_graph(&self) -> DependencyGraph {
        GraphInspector::inspect(self.context.container())
    }

    pub fn enable_shutdown_hooks(&mut self) -> &mut Self {
        self.shutdown_hooks_enabled = true;
        self
    }

    /// Registers routes, applies middleware layers, and invokes module init/bootstrap hooks.
    pub async fn init(&mut self) -> Result<&mut Self, CoreError> {
        if self.router.is_none() {
            let resolver = RoutesResolver::new(
                self.context.container().clone(),
                self.context.injector().clone(),
            );
            let mut router = resolver.resolve().await?;
            let app_cfg = self.context.container().application_config();
            for mw in app_cfg.get_global_middlewares().into_iter().rev() {
                router = router.layer(middleware::from_fn_with_state(
                    mw,
                    |State(mw): State<Arc<dyn VantaMiddleware>>, req, next| async move {
                        mw.use_middleware(req, MiddlewareNext::new(next)).await
                    },
                ));
            }
            if let Some(cors) = app_cfg.get_cors() {
                router = router.layer(middleware::from_fn_with_state(cors, apply_cors_headers));
            }
            self.router = Some(router);
        }
        self.context.init().await?;
        Ok(self)
    }

    /// Initializes the application if needed and returns a cloneable `axum::Router`.
    pub async fn into_router(&mut self) -> Result<Router, CoreError> {
        self.init().await?;
        Ok(self
            .router
            .clone()
            .expect("Router should be built after init()"))
    }

    /// Initializes and serves the HTTP application on `addr` (e.g. `"127.0.0.1:3000"`).
    pub async fn listen(&mut self, addr: &str) -> Result<(), CoreError> {
        let router = self.into_router().await?;
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| CoreError::BootstrapFailed(format!("Failed to bind {addr}: {e}")))?;

        if self.shutdown_hooks_enabled {
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await
                .map_err(|e| CoreError::BootstrapFailed(format!("HTTP server error: {e}")))?;
            self.context.close(Some("SIGINT")).await?;
        } else {
            axum::serve(listener, router)
                .await
                .map_err(|e| CoreError::BootstrapFailed(format!("HTTP server error: {e}")))?;
        }
        Ok(())
    }

    pub async fn close(&self, signal: Option<&str>) -> Result<(), CoreError> {
        self.context.close(signal).await
    }
}

async fn apply_cors_headers(State(cors): State<CorsOptions>, req: Request, next: Next) -> Response {
    let is_preflight = req.method() == Method::OPTIONS;
    let mut response = if is_preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };

    let headers = response.headers_mut();
    if let Ok(val) = HeaderValue::from_str(&cors.allow_origin) {
        headers.insert(HeaderName::from_static("access-control-allow-origin"), val);
    }
    if let Ok(val) = HeaderValue::from_str(&cors.allow_methods) {
        headers.insert(HeaderName::from_static("access-control-allow-methods"), val);
    }
    if let Ok(val) = HeaderValue::from_str(&cors.allow_headers) {
        headers.insert(HeaderName::from_static("access-control-allow-headers"), val);
    }
    if cors.allow_credentials {
        headers.insert(
            HeaderName::from_static("access-control-allow-credentials"),
            HeaderValue::from_static("true"),
        );
    }
    response
}
