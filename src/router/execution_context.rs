use crate::{
    di::{ContextId, Injector, Module, ModuleRef, VantaContainer},
    error::{CoreError, HttpException},
    lifecycle::BoxFuture,
    pipeline::{
        ArgumentMetadata, CallHandler, CanActivate, ExecutionContext, MetadataMap, ParamType,
        PipeTransform, VantaInterceptor, resolve_enhancers,
    },
    router::{
        context::{MAX_BODY_BYTES, RouteContext, parse_query_map},
        controller::{ControllerRegistration, RouteDefinition},
        exceptions_handler::ExceptionsHandler,
    },
};
use axum::{
    body::{Body, to_bytes},
    extract::Request,
    response::Response,
};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

/// Wraps a controller route with the request lifecycle:
/// `ContextId` -> Guards -> Interceptors (before) -> Pipes -> Handler -> Interceptors (after) -> Exception Filters.
#[derive(Clone)]
pub struct RouterExecutionContext {
    container: Arc<VantaContainer>,
    module: Arc<Module>,
    module_ref: ModuleRef,
    controller_name: &'static str,
    controller_metadata: MetadataMap,
    route: RouteDefinition,
    guards: Vec<Arc<dyn CanActivate>>,
    interceptors: Vec<Arc<dyn VantaInterceptor>>,
    pipes: Vec<Arc<dyn PipeTransform>>,
    exceptions_handler: ExceptionsHandler,
}

impl RouterExecutionContext {
    pub async fn build(
        container: Arc<VantaContainer>,
        module: Arc<Module>,
        module_ref: ModuleRef,
        injector: &Arc<Injector>,
        controller: &ControllerRegistration,
        route: RouteDefinition,
    ) -> Result<Self, CoreError> {
        let config = container.application_config();

        // Guards, interceptors, and pipes execute in order: Global -> Controller -> Route.
        let mut guards = config
            .resolve_global_guards(&container, injector, &module_ref)
            .await?;
        guards.extend(resolve_enhancers(&controller.guards, &module_ref).await?);
        guards.extend(resolve_enhancers(&route.guards, &module_ref).await?);

        let mut interceptors = config
            .resolve_global_interceptors(&container, injector, &module_ref)
            .await?;
        interceptors.extend(resolve_enhancers(&controller.interceptors, &module_ref).await?);
        interceptors.extend(resolve_enhancers(&route.interceptors, &module_ref).await?);

        let mut pipes = config
            .resolve_global_pipes(&container, injector, &module_ref)
            .await?;
        pipes.extend(resolve_enhancers(&controller.pipes, &module_ref).await?);
        pipes.extend(resolve_enhancers(&route.pipes, &module_ref).await?);

        // Exception filters execute in reverse specificity: Route -> Controller -> Global.
        let mut filters = resolve_enhancers(&route.filters, &module_ref).await?;
        let mut ctrl_filters = resolve_enhancers(&controller.filters, &module_ref).await?;
        ctrl_filters.reverse();
        filters.extend(ctrl_filters);
        let mut global_filters = config
            .resolve_global_filters(&container, injector, &module_ref)
            .await?;
        global_filters.reverse();
        filters.extend(global_filters);

        Ok(Self {
            container,
            module,
            module_ref,
            controller_name: controller.name,
            controller_metadata: controller.metadata.clone(),
            route,
            guards,
            interceptors,
            pipes,
            exceptions_handler: ExceptionsHandler::new(filters),
        })
    }

    pub async fn execute(&self, mut req: Request, mut params: HashMap<String, String>) -> Response {
        let context_id = ContextId::next();
        let mut exec_ctx = ExecutionContext {
            method: req.method().clone(),
            uri: req.uri().clone(),
            headers: req.headers().clone(),
            extensions: std::mem::take(req.extensions_mut()),
            controller_name: self.controller_name,
            handler_name: self.route.handler_name,
            module_name: self.module.name,
            context_id,
            controller_metadata: self.controller_metadata.clone(),
            handler_metadata: self.route.metadata.clone(),
        };
        exec_ctx.insert_extension(context_id);

        let result = self.run_pipeline(&mut exec_ctx, req, &mut params).await;

        let response = match result {
            Ok(res) => res,
            Err(err) => self.exceptions_handler.handle(err, &exec_ctx).await,
        };

        self.container.clear_request_context(context_id);
        response
    }

    async fn run_pipeline(
        &self,
        exec_ctx: &mut ExecutionContext,
        mut req: Request,
        params: &mut HashMap<String, String>,
    ) -> Result<Response, HttpException> {
        for guard in &self.guards {
            if !guard.can_activate(exec_ctx).await? {
                return Err(HttpException::forbidden("Forbidden resource"));
            }
        }

        // Propagate any extensions added by guards (e.g. auth claims) onto the Request.
        *req.extensions_mut() = exec_ctx.extensions.clone();

        let pipes = &self.pipes;
        let body_schema = self.route.body_schema.as_ref();
        let handler = &self.route.handler;
        let module_ref = &self.module_ref;
        let context_id = exec_ctx.context_id;
        let mut owned_params = std::mem::take(params);

        let terminal = CallHandler::new(move |req| {
            Box::pin(async move {
                let req = apply_pipes(req, &mut owned_params, pipes, body_schema).await?;
                let route_ctx =
                    RouteContext::new(req, owned_params, context_id, module_ref.clone());
                (handler)(route_ctx).await
            })
        });

        invoke_interceptors(&self.interceptors, exec_ctx, req, terminal).await
    }
}

fn invoke_interceptors<'a>(
    interceptors: &'a [Arc<dyn VantaInterceptor>],
    exec_ctx: &'a ExecutionContext,
    req: Request,
    terminal: CallHandler<'a>,
) -> BoxFuture<'a, Result<Response, HttpException>> {
    match interceptors.split_first() {
        None => Box::pin(terminal.handle(req)),
        Some((head, tail)) => {
            let next = CallHandler::new(move |next_req| {
                invoke_interceptors(tail, exec_ctx, next_req, terminal)
            });
            head.intercept(exec_ctx, req, next)
        }
    }
}

async fn apply_pipes(
    mut req: Request,
    params: &mut HashMap<String, String>,
    pipes: &[Arc<dyn PipeTransform>],
    body_schema: Option<&crate::validation::ValidationSchema>,
) -> Result<Request, HttpException> {
    if pipes.is_empty() {
        return Ok(req);
    }

    pipe_path_params(params, pipes).await?;
    pipe_query_params(&mut req, pipes).await?;
    pipe_json_body(req, pipes, body_schema).await
}

async fn run_pipe_chain(
    mut current: Value,
    metadata: &ArgumentMetadata,
    pipes: &[Arc<dyn PipeTransform>],
) -> Result<Value, HttpException> {
    for pipe in pipes {
        current = pipe.transform(current, metadata).await?;
    }
    Ok(current)
}

async fn pipe_path_params(
    params: &mut HashMap<String, String>,
    pipes: &[Arc<dyn PipeTransform>],
) -> Result<(), HttpException> {
    for (key, val) in params.iter_mut() {
        let metadata = ArgumentMetadata {
            param_type: ParamType::Param,
            data: Some(key.clone()),
            schema: None,
        };
        let transformed = run_pipe_chain(Value::String(val.clone()), &metadata, pipes).await?;
        *val = match transformed {
            Value::String(s) => s,
            other => other.to_string(),
        };
    }
    Ok(())
}

async fn pipe_query_params(
    req: &mut Request,
    pipes: &[Arc<dyn PipeTransform>],
) -> Result<(), HttpException> {
    let Some(query_str) = req.uri().query().map(str::to_string) else {
        return Ok(());
    };
    let metadata = ArgumentMetadata {
        param_type: ParamType::Query,
        data: None,
        schema: None,
    };
    let transformed =
        run_pipe_chain(Value::Object(parse_query_map(&query_str)), &metadata, pipes).await?;
    if let Value::Object(obj) = transformed {
        let encoded: Vec<String> = obj
            .into_iter()
            .map(|(k, v)| {
                let s = match v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                format!("{k}={s}")
            })
            .collect();
        let path = req.uri().path().to_string();
        let new_uri_str = if encoded.is_empty() {
            path
        } else {
            format!("{path}?{}", encoded.join("&"))
        };
        if let Ok(new_uri) = new_uri_str.parse() {
            *req.uri_mut() = new_uri;
        }
    }
    Ok(())
}

async fn pipe_json_body(
    req: Request,
    pipes: &[Arc<dyn PipeTransform>],
    body_schema: Option<&crate::validation::ValidationSchema>,
) -> Result<Request, HttpException> {
    let is_json = req
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("application/json"));

    if !is_json {
        return Ok(req);
    }

    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|e| HttpException::bad_request(format!("Failed to read request body: {e}")))?;

    let transformed_bytes = if bytes.is_empty() {
        bytes.to_vec()
    } else {
        let initial: Value = serde_json::from_slice(&bytes)
            .map_err(|e| HttpException::bad_request(format!("Invalid JSON payload: {e}")))?;
        let metadata = ArgumentMetadata {
            param_type: ParamType::Body,
            data: None,
            schema: body_schema.cloned(),
        };
        let transformed = run_pipe_chain(initial, &metadata, pipes).await?;
        serde_json::to_vec(&transformed).map_err(|e| {
            HttpException::internal_server_error(format!("Failed to serialize piped body: {e}"))
        })?
    };

    Ok(Request::from_parts(parts, Body::from(transformed_bytes)))
}
