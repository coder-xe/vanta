use crate::{
    app::config::VersioningType,
    di::{Injector, ModuleRef, VantaContainer},
    error::{CoreError, HttpException},
    pipeline::{MiddlewareNext, MiddlewareRoute, VantaMiddleware},
    router::{
        controller::RouteMethod, execution_context::RouterExecutionContext,
        path_factory::RoutePathFactory,
    },
};
use axum::{
    Router,
    extract::{RawPathParams, Request, State},
    http::{HeaderMap, Method, header::ACCEPT},
    middleware,
    response::IntoResponse,
    routing::{MethodRouter, delete, get, patch, post, put},
};
use std::{collections::HashMap, sync::Arc};

struct ResolvedMiddlewareConfig {
    middlewares: Vec<Arc<dyn VantaMiddleware>>,
    routes: Vec<MiddlewareRoute>,
    excludes: Vec<MiddlewareRoute>,
}

struct VersionedEndpoint {
    version: Option<String>,
    exec_ctx: Arc<RouterExecutionContext>,
}

struct RouteSlot {
    method: RouteMethod,
    axum_path: String,
    unprefixed_path: String,
    endpoints: Vec<VersionedEndpoint>,
}

/// Resolves all modules' controllers and middleware configurations into an `axum::Router`.
pub struct RoutesResolver {
    container: Arc<VantaContainer>,
    injector: Arc<Injector>,
}

impl RoutesResolver {
    pub fn new(container: Arc<VantaContainer>, injector: Arc<Injector>) -> Self {
        Self {
            container,
            injector,
        }
    }

    pub async fn resolve(&self) -> Result<Router, CoreError> {
        let config = self.container.application_config();
        let global_prefix = config.get_global_prefix();
        let excludes = config.get_global_prefix_excludes();
        let versioning = config.get_versioning();

        let modules = self.container.get_modules_ordered();
        let mut all_middlewares = Vec::new();
        for module in &modules {
            let module_ref = ModuleRef::new(
                self.container.clone(),
                module.clone(),
                self.injector.clone(),
            );
            for mw_cfg in module.middlewares() {
                let mut resolved_mws = Vec::with_capacity(mw_cfg.middlewares.len());
                for entry in mw_cfg.middlewares {
                    resolved_mws.push(entry.resolve(&module_ref).await?);
                }
                all_middlewares.push(ResolvedMiddlewareConfig {
                    middlewares: resolved_mws,
                    routes: mw_cfg.routes,
                    excludes: mw_cfg.excludes,
                });
            }
        }

        let mut slots: HashMap<(String, String), RouteSlot> = HashMap::new();
        let mut slot_order: Vec<(String, String)> = Vec::new();

        for module in modules {
            let module_ref = ModuleRef::new(
                self.container.clone(),
                module.clone(),
                self.injector.clone(),
            );

            for ctrl_reg in module.controller_registrations() {
                let ctrl_wrapper = module.get_controller(&ctrl_reg.type_id).ok_or_else(|| {
                    CoreError::BootstrapFailed(format!(
                        "Controller '{}' wrapper missing from module '{}'",
                        ctrl_reg.name, module.name
                    ))
                })?;

                let ctrl_instance = ctrl_wrapper.get_static_instance().ok_or_else(|| {
                    CoreError::BootstrapFailed(format!(
                        "Controller '{}' was not instantiated before routing",
                        ctrl_reg.name
                    ))
                })?;

                let routes = (ctrl_reg.build_routes)(ctrl_instance);

                for route in routes {
                    let (axum_path, unprefixed_path) = RoutePathFactory::build(
                        &global_prefix,
                        &excludes,
                        versioning.as_ref(),
                        ctrl_reg.version.as_deref(),
                        route.version.as_deref(),
                        &ctrl_reg.prefix,
                        &route.path,
                    );

                    let effective_version =
                        route.version.clone().or_else(|| ctrl_reg.version.clone());

                    let exec_ctx = Arc::new(
                        RouterExecutionContext::build(
                            self.container.clone(),
                            module.clone(),
                            module_ref.clone(),
                            &self.injector,
                            &ctrl_reg,
                            route.clone(),
                        )
                        .await?,
                    );

                    let key = (format!("{:?}", route.method), axum_path.clone());
                    let allows_multi_version = matches!(
                        versioning,
                        Some(VersioningType::Header { .. } | VersioningType::MediaType { .. })
                    );

                    if let Some(slot) = slots.get_mut(&key) {
                        let duplicate_version = !allows_multi_version
                            || slot
                                .endpoints
                                .iter()
                                .any(|ep| ep.version == effective_version);
                        if duplicate_version {
                            return Err(CoreError::DuplicateRoute(format!(
                                "{} {} is already registered",
                                key.0, key.1
                            )));
                        }
                        slot.endpoints.push(VersionedEndpoint {
                            version: effective_version,
                            exec_ctx,
                        });
                    } else {
                        slot_order.push(key.clone());
                        slots.insert(
                            key,
                            RouteSlot {
                                method: route.method,
                                axum_path,
                                unprefixed_path,
                                endpoints: vec![VersionedEndpoint {
                                    version: effective_version,
                                    exec_ctx,
                                }],
                            },
                        );
                    }
                }
            }
        }

        let mut router = Router::new();
        for key in slot_order {
            let slot = slots.remove(&key).expect("slot present");
            let http_method = to_http_method(slot.method);
            let mut method_router =
                build_method_router(slot.method, slot.endpoints, versioning.clone());

            let matching_mws = matching_middlewares(
                &all_middlewares,
                &slot.axum_path,
                &slot.unprefixed_path,
                &http_method,
            );
            for mw in matching_mws.into_iter().rev() {
                method_router = method_router.layer(middleware::from_fn_with_state(
                    mw,
                    |State(mw): State<Arc<dyn VantaMiddleware>>, req, next| async move {
                        mw.use_middleware(req, MiddlewareNext::new(next)).await
                    },
                ));
            }

            router = router.route(&slot.axum_path, method_router);
        }

        Ok(router)
    }
}

fn build_method_router(
    method: RouteMethod,
    endpoints: Vec<VersionedEndpoint>,
    versioning: Option<VersioningType>,
) -> MethodRouter {
    let state = Arc::new((endpoints, versioning));

    let handler =
        move |State(state): State<Arc<(Vec<VersionedEndpoint>, Option<VersioningType>)>>,
              raw_params: RawPathParams,
              req: Request| async move {
            let (endpoints, versioning) = &*state;
            let selected = select_endpoint(endpoints, versioning.as_ref(), req.headers());
            let Some(exec_ctx) = selected else {
                return HttpException::not_found("Requested API version not found").into_response();
            };

            let mut params = HashMap::new();
            for (k, v) in &raw_params {
                params.insert(k.to_string(), v.to_string());
            }
            exec_ctx.execute(req, params).await
        };

    match method {
        RouteMethod::Get => get(handler).with_state(state),
        RouteMethod::Post => post(handler).with_state(state),
        RouteMethod::Put => put(handler).with_state(state),
        RouteMethod::Patch => patch(handler).with_state(state),
        RouteMethod::Delete => delete(handler).with_state(state),
    }
}

fn select_endpoint<'a>(
    endpoints: &'a [VersionedEndpoint],
    versioning: Option<&VersioningType>,
    headers: &HeaderMap,
) -> Option<&'a Arc<RouterExecutionContext>> {
    let requested = match versioning {
        Some(VersioningType::Header {
            header,
            default_version,
        }) => headers
            .get(header.as_str())
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .or_else(|| default_version.clone()),
        Some(VersioningType::MediaType {
            key,
            default_version,
        }) => headers
            .get(ACCEPT)
            .and_then(|v| v.to_str().ok())
            .and_then(|accept| extract_media_type_version(accept, key))
            .or_else(|| default_version.clone()),
        _ => return endpoints.first().map(|ep| &ep.exec_ctx),
    };

    match requested {
        Some(ref req_v) => endpoints
            .iter()
            .find(|ep| ep.version.as_deref() == Some(req_v.as_str()))
            .or_else(|| endpoints.iter().find(|ep| ep.version.is_none()))
            .map(|ep| &ep.exec_ctx),
        None => endpoints
            .iter()
            .find(|ep| ep.version.is_none())
            .map(|ep| &ep.exec_ctx),
    }
}

fn extract_media_type_version(accept: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    for part in accept.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&prefix) {
            return Some(val.trim_matches('"').to_string());
        }
    }
    None
}

fn to_http_method(method: RouteMethod) -> Method {
    match method {
        RouteMethod::Get => Method::GET,
        RouteMethod::Post => Method::POST,
        RouteMethod::Put => Method::PUT,
        RouteMethod::Patch => Method::PATCH,
        RouteMethod::Delete => Method::DELETE,
    }
}

fn matching_middlewares(
    configs: &[ResolvedMiddlewareConfig],
    axum_path: &str,
    unprefixed_path: &str,
    method: &Method,
) -> Vec<Arc<dyn VantaMiddleware>> {
    let mut matched = Vec::new();
    for cfg in configs {
        let included = cfg
            .routes
            .iter()
            .any(|r| route_matches(r, axum_path, unprefixed_path, method));
        let excluded = cfg
            .excludes
            .iter()
            .any(|r| route_matches(r, axum_path, unprefixed_path, method));
        if included && !excluded {
            matched.extend(cfg.middlewares.iter().cloned());
        }
    }
    matched
}

fn route_matches(
    pattern: &MiddlewareRoute,
    axum_path: &str,
    unprefixed_path: &str,
    method: &Method,
) -> bool {
    if let Some(m) = &pattern.method
        && m != method
    {
        return false;
    }
    let axum_pat = RoutePathFactory::to_axum_params(&pattern.path);
    RoutePathFactory::matches_pattern(unprefixed_path, &axum_pat)
        || RoutePathFactory::matches_pattern(axum_path, &axum_pat)
}
