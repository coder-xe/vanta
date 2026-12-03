use axum::{
    Json,
    response::{IntoResponse, Response},
};
use serde_json::json;
use vanta::prelude::*;

/// Custom exception filter enriching error responses with request path and framework metadata.
#[derive(Injectable, Default, Clone, Copy)]
pub struct HttpExceptionFilter;

impl ExceptionFilter for HttpExceptionFilter {
    fn catch<'a>(
        &'a self,
        exception: &'a HttpException,
        ctx: &'a ExecutionContext,
    ) -> BoxFuture<'a, Option<Response>> {
        Box::pin(async move {
            let mut payload = exception.to_json();
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("path".to_string(), json!(ctx.uri.path()));
                obj.insert("controller".to_string(), json!(ctx.controller()));
            }
            Some((exception.status, Json(payload)).into_response())
        })
    }
}
