use axum::{extract::Request, http::HeaderValue, response::Response};
use vanta::prelude::*;

/// Middleware tagging incoming controller requests with `x-vanta-middleware: active`.
#[derive(Injectable, Default, Clone, Copy)]
pub struct RequestMarkerMiddleware;

impl VantaMiddleware for RequestMarkerMiddleware {
    fn use_middleware(&self, req: Request, next: MiddlewareNext) -> BoxFuture<'_, Response> {
        Box::pin(async move {
            let mut res = next.run(req).await;
            res.headers_mut()
                .insert("x-vanta-middleware", HeaderValue::from_static("active"));
            res
        })
    }
}
