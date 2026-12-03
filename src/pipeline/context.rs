use crate::{
    di::{ContextId, Injectable, ModuleRef},
    error::CoreError,
    lifecycle::BoxFuture,
    pipeline::MetadataMap,
};
use axum::http::{Extensions, HeaderMap, Method, Uri};
use serde::de::DeserializeOwned;

/// Request execution context passed to Guards, Interceptors, and Exception Filters.
pub struct ExecutionContext {
    pub method: Method,
    pub uri: Uri,
    pub headers: HeaderMap,
    pub extensions: Extensions,
    pub controller_name: &'static str,
    pub handler_name: &'static str,
    pub module_name: &'static str,
    pub context_id: ContextId,
    pub controller_metadata: MetadataMap,
    pub handler_metadata: MetadataMap,
}

impl ExecutionContext {
    pub fn controller(&self) -> &'static str {
        self.controller_name
    }

    pub fn handler(&self) -> &'static str {
        self.handler_name
    }

    pub fn module_name(&self) -> &'static str {
        self.module_name
    }

    pub fn context_id(&self) -> ContextId {
        self.context_id
    }

    pub fn extension<T: Clone + Send + Sync + 'static>(&self) -> Option<&T> {
        self.extensions.get::<T>()
    }

    pub fn insert_extension<T: Clone + Send + Sync + 'static>(&mut self, val: T) {
        self.extensions.insert(val);
    }

    pub fn get_metadata<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.handler_metadata
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn get_controller_metadata<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.controller_metadata
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }
}

/// Helper for reading route and controller metadata inside Guards and Interceptors.
#[derive(Default, Clone, Copy)]
pub struct Reflector;

impl Reflector {
    pub fn new() -> Self {
        Self
    }

    /// Reads handler-level metadata for `key`.
    pub fn get<T: DeserializeOwned>(key: &str, ctx: &ExecutionContext) -> Option<T> {
        ctx.get_metadata(key)
    }

    /// Reads controller-level metadata for `key`.
    pub fn get_class<T: DeserializeOwned>(key: &str, ctx: &ExecutionContext) -> Option<T> {
        ctx.get_controller_metadata(key)
    }

    /// Reads handler metadata, falling back to controller metadata if not present on the handler.
    pub fn get_all_and_override<T: DeserializeOwned>(
        key: &str,
        ctx: &ExecutionContext,
    ) -> Option<T> {
        ctx.get_metadata(key)
            .or_else(|| ctx.get_controller_metadata(key))
    }

    /// Merges array metadata from both controller and handler.
    pub fn get_all_and_merge<T: DeserializeOwned>(key: &str, ctx: &ExecutionContext) -> Vec<T> {
        let mut merged = ctx
            .get_controller_metadata::<Vec<T>>(key)
            .unwrap_or_default();
        if let Some(handler_vals) = ctx.get_metadata::<Vec<T>>(key) {
            merged.extend(handler_vals);
        }
        merged
    }
}

impl Injectable for Reflector {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async { Ok(Self) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::di::STATIC_CONTEXT;
    use serde_json::json;
    use std::collections::HashMap;

    fn sample_context() -> ExecutionContext {
        let mut controller_metadata = HashMap::new();
        controller_metadata.insert("roles".to_string(), json!(["user"]));
        controller_metadata.insert("tags".to_string(), json!(["ctrl"]));

        let mut handler_metadata = HashMap::new();
        handler_metadata.insert("roles".to_string(), json!(["admin"]));
        handler_metadata.insert("tags".to_string(), json!(["route"]));

        ExecutionContext {
            method: Method::GET,
            uri: Uri::from_static("/items"),
            headers: HeaderMap::new(),
            extensions: Extensions::new(),
            controller_name: "ItemsCtrl",
            handler_name: "list",
            module_name: "ItemsModule",
            context_id: STATIC_CONTEXT,
            controller_metadata,
            handler_metadata,
        }
    }

    #[test]
    fn reflector_overrides_and_merges_metadata() {
        let ctx = sample_context();
        assert_eq!(
            Reflector::get_all_and_override::<Vec<String>>("roles", &ctx),
            Some(vec!["admin".to_string()])
        );
        assert_eq!(
            Reflector::get_all_and_merge::<String>("tags", &ctx),
            vec!["ctrl".to_string(), "route".to_string()]
        );
    }
}
