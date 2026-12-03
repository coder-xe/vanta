use crate::{
    app::VantaApplicationContext,
    di::{ContextId, ModuleRef},
    error::{CoreError, HttpException},
    lifecycle::BoxFuture,
    pipeline::{ArgumentMetadata, CanActivate, ExecutionContext, ParamType, PipeTransform},
};
use axum::http::{Extensions, HeaderMap, Method, Uri};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

/// Async handler function for a microservice message or event pattern.
pub type MessageHandlerFn = Arc<
    dyn Fn(Value, ContextId, ModuleRef) -> BoxFuture<'static, Result<Value, HttpException>>
        + Send
        + Sync,
>;

/// Standalone microservice runtime sharing the `VantaContainer` DI engine and enhancers.
pub struct VantaMicroservice {
    context: VantaApplicationContext,
    handlers: HashMap<String, MessageHandlerFn>,
    shutdown_hooks_enabled: bool,
}

impl VantaMicroservice {
    pub fn new(context: VantaApplicationContext) -> Self {
        Self {
            context,
            handlers: HashMap::new(),
            shutdown_hooks_enabled: false,
        }
    }

    pub fn context(&self) -> &VantaApplicationContext {
        &self.context
    }

    pub async fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, CoreError> {
        self.context.get::<T>().await
    }

    pub fn use_global_guard(&self, guard: impl CanActivate + 'static) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_guards([Arc::new(guard) as Arc<dyn CanActivate>]);
        self
    }

    pub fn use_global_pipe(&self, pipe: impl PipeTransform + 'static) -> &Self {
        self.context
            .container()
            .application_config()
            .use_global_pipes([Arc::new(pipe) as Arc<dyn PipeTransform>]);
        self
    }

    pub fn message_pattern<F, Fut>(&mut self, pattern: impl Into<String>, handler: F) -> &mut Self
    where
        F: Fn(Value, ContextId, ModuleRef) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Value, HttpException>> + Send + 'static,
    {
        let h = Arc::new(handler);
        self.handlers.insert(
            pattern.into(),
            Arc::new(move |payload, ctx_id, mref| Box::pin(h(payload, ctx_id, mref))),
        );
        self
    }

    pub fn enable_shutdown_hooks(&mut self) -> &mut Self {
        self.shutdown_hooks_enabled = true;
        self
    }

    pub async fn init(&mut self) -> Result<&mut Self, CoreError> {
        self.context.init().await?;
        Ok(self)
    }

    /// Dispatches a message to `pattern` through global guards and pipes.
    pub async fn send(&self, pattern: &str, mut payload: Value) -> Result<Value, HttpException> {
        let handler = self
            .handlers
            .get(pattern)
            .ok_or_else(|| HttpException::not_found(format!("No handler for pattern '{pattern}'")))?
            .clone();

        let context_id = ContextId::next();
        let container = self.context.container();
        let injector = self.context.injector();
        let root_mod = container
            .get_modules_ordered()
            .into_iter()
            .find(|m| !m.is_global)
            .ok_or_else(|| HttpException::internal_server_error("Root module not found"))?;
        let module_ref = ModuleRef::new(container.clone(), root_mod.clone(), injector.clone());

        let mut exec_ctx = ExecutionContext {
            method: Method::POST,
            uri: Uri::from_static("/microservice"),
            headers: HeaderMap::new(),
            extensions: Extensions::new(),
            controller_name: "Microservice",
            handler_name: "message_pattern",
            module_name: root_mod.name,
            context_id,
            controller_metadata: HashMap::new(),
            handler_metadata: HashMap::new(),
        };

        let result = async {
            let config = container.application_config();
            for guard in config
                .resolve_global_guards(container, injector, &module_ref)
                .await?
            {
                if !guard.can_activate(&mut exec_ctx).await? {
                    return Err(HttpException::forbidden("Forbidden microservice call"));
                }
            }

            let meta = ArgumentMetadata {
                param_type: ParamType::Body,
                data: None,
                schema: None,
            };
            for pipe in config
                .resolve_global_pipes(container, injector, &module_ref)
                .await?
            {
                payload = pipe.transform(payload, &meta).await?;
            }

            handler(payload, context_id, module_ref).await
        }
        .await;

        container.clear_request_context(context_id);
        result
    }

    /// Emits a fire-and-forget event to `event` pattern.
    pub async fn emit(&self, event: &str, payload: Value) -> Result<(), HttpException> {
        if self.handlers.contains_key(event) {
            let _ = self.send(event, payload).await?;
        }
        Ok(())
    }

    pub async fn listen(&mut self) -> Result<(), CoreError> {
        self.init().await?;
        if self.shutdown_hooks_enabled {
            let _ = tokio::signal::ctrl_c().await;
            self.context.close(Some("SIGINT")).await?;
        }
        Ok(())
    }
}
