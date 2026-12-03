//! Dynamic OpenAPI 3.1 specification builder, Swagger UI controller, and module for `vanta`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::response::Html;
use serde::{Deserialize, Serialize};

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};
use crate::router::{Controller, RouteDefinition, RouteMethod, RoutePathFactory};
use crate::tooling::DiscoveryService;

/// OpenAPI document metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenApiInfo {
    /// API title.
    pub title: String,
    /// API version.
    pub version: String,
    /// Optional description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A single OpenAPI operation entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenApiOperation {
    /// Optional summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Operation tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// OpenAPI 3.1 document representation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenApiDocument {
    /// OpenAPI version (e.g. `"3.1.0"`).
    pub openapi: String,
    /// API metadata.
    pub info: OpenApiInfo,
    /// Map of path -> HTTP method -> operation.
    pub paths: BTreeMap<String, BTreeMap<String, OpenApiOperation>>,
}

impl OpenApiDocument {
    /// Creates a new OpenAPI 3.1 document.
    pub fn new(title: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            openapi: "3.1.0".to_string(),
            info: OpenApiInfo {
                title: title.into(),
                version: version.into(),
                description: None,
            },
            paths: BTreeMap::new(),
        }
    }

    /// Registers an operation for `path` and HTTP `method`.
    pub fn add_operation(
        &mut self,
        path: impl Into<String>,
        method: impl Into<String>,
        operation: OpenApiOperation,
    ) {
        self.paths
            .entry(path.into())
            .or_default()
            .insert(method.into().to_ascii_lowercase(), operation);
    }

    /// Serializes the document to pretty JSON.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Injectable OpenAPI service that dynamically discovers registered controllers and routes
/// via [`DiscoveryService`].
#[derive(Clone)]
pub struct OpenApiService {
    base: OpenApiDocument,
    discovery: Option<Arc<DiscoveryService>>,
}

impl std::fmt::Debug for OpenApiService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenApiService")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl OpenApiService {
    /// Creates a new [`OpenApiService`] with a static base [`OpenApiDocument`].
    pub fn new(document: OpenApiDocument) -> Self {
        Self {
            base: document,
            discovery: None,
        }
    }

    /// Creates a new [`OpenApiService`] backed by [`DiscoveryService`] for dynamic route scanning.
    pub fn with_discovery(document: OpenApiDocument, discovery: Arc<DiscoveryService>) -> Self {
        Self {
            base: document,
            discovery: Some(discovery),
        }
    }

    /// Dynamically builds the [`OpenApiDocument`] from all registered controllers in the container,
    /// merged with any manually added operations in `self.base`.
    pub fn document(&self) -> OpenApiDocument {
        let mut doc = self.base.clone();
        let Some(discovery) = &self.discovery else {
            return doc;
        };

        for module in discovery.container().get_modules_ordered() {
            for reg in module.controller_registrations() {
                if reg.name.ends_with("OpenApiController") {
                    continue;
                }
                let Some(wrapper) = module.get_controller(&reg.type_id) else {
                    continue;
                };
                let Some(instance) = wrapper.get_static_instance() else {
                    continue;
                };
                let routes = (reg.build_routes)(instance);
                let tag = reg
                    .name
                    .rsplit("::")
                    .next()
                    .unwrap_or(reg.name)
                    .to_string();

                for route in routes {
                    let (_, axum_path) = RoutePathFactory::build(
                        "",
                        &[],
                        None,
                        reg.version.as_deref(),
                        route.version.as_deref(),
                        &reg.prefix,
                        &route.path,
                    );
                    let method = match route.method {
                        RouteMethod::Get => "get",
                        RouteMethod::Post => "post",
                        RouteMethod::Put => "put",
                        RouteMethod::Patch => "patch",
                        RouteMethod::Delete => "delete",
                    };
                    doc.add_operation(
                        axum_path,
                        method,
                        OpenApiOperation {
                            summary: Some(route.handler_name.to_string()),
                            tags: vec![tag.clone()],
                        },
                    );
                }
            }
        }

        doc
    }

    /// Returns a mutable reference to the base [`OpenApiDocument`].
    pub fn document_mut(&mut self) -> &mut OpenApiDocument {
        &mut self.base
    }
}

impl Injectable for OpenApiService {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let base = OpenApiDocument::new("Vanta API", "0.1.0");
            let discovery = module_ref.resolve::<DiscoveryService>(context_id).await.ok();
            Ok(match discovery {
                Some(d) => Self::with_discovery(base, d),
                None => Self::new(base),
            })
        })
    }
}

/// Built-in controller exposing `GET /api-json` (OpenAPI JSON) and `GET /api` (Swagger UI).
pub struct OpenApiController {
    openapi: Arc<OpenApiService>,
}

impl Injectable for OpenApiController {
    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move {
            let openapi = module_ref.resolve::<OpenApiService>(context_id).await?;
            Ok(Self { openapi })
        })
    }
}

impl Controller for OpenApiController {
    fn prefix() -> &'static str {
        "/"
    }

    fn routes(self: Arc<Self>) -> Vec<RouteDefinition> {
        let openapi_json = Arc::clone(&self.openapi);
        let spec_route = RouteDefinition::new(RouteMethod::Get, "/api-json", "openapi_json", move |_ctx| {
            let openapi = Arc::clone(&openapi_json);
            async move { Ok(axum::response::IntoResponse::into_response(Json(openapi.document()))) }
        });

        let ui_route = RouteDefinition::new(RouteMethod::Get, "/api", "swagger_ui", move |_ctx| async move {
            let html = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>Vanta Swagger UI</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css" />
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.onload = () => {
      SwaggerUIBundle({ url: '/api-json', dom_id: '#swagger-ui' });
    };
  </script>
</body>
</html>"#;
            Ok(axum::response::IntoResponse::into_response(Html(html)))
        });

        vec![spec_route, ui_route]
    }
}

/// Module that registers [`OpenApiService`] and mounts [`OpenApiController`] (`/api` and `/api-json`).
pub struct OpenApiModule;

impl VantaModule for OpenApiModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<OpenApiService>()
            .export::<OpenApiService>()
            .controller::<OpenApiController>()
            .build()
    }
}
