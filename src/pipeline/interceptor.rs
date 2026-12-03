use crate::{
    di::{ContextId, Injectable, ModuleRef},
    error::{CoreError, HttpException},
    lifecycle::BoxFuture,
    pipeline::ExecutionContext,
};
use axum::{extract::Request, response::Response};
use std::time::Instant;

/// Continuation passed to `VantaInterceptor::intercept`, wrapping the next interceptor or route handler.
pub struct CallHandler<'a> {
    handler: Box<dyn FnOnce(Request) -> BoxFuture<'a, Result<Response, HttpException>> + Send + 'a>,
}

impl<'a> CallHandler<'a> {
    pub fn new<F>(f: F) -> Self
    where
        F: FnOnce(Request) -> BoxFuture<'a, Result<Response, HttpException>> + Send + 'a,
    {
        Self {
            handler: Box::new(f),
        }
    }

    pub async fn handle(self, req: Request) -> Result<Response, HttpException> {
        (self.handler)(req).await
    }
}

/// Interceptor contract executing before and after the route handler.
pub trait VantaInterceptor: Send + Sync {
    fn intercept<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        req: Request,
        next: CallHandler<'a>,
    ) -> BoxFuture<'a, Result<Response, HttpException>>;
}

/// Built-in logging interceptor recording request timing in the `x-response-time-ms` header.
#[derive(Debug, Default, Clone, Copy)]
pub struct LoggingInterceptor;

impl Injectable for LoggingInterceptor {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async { Ok(Self) })
    }
}

impl VantaInterceptor for LoggingInterceptor {
    fn intercept<'a>(
        &'a self,
        _ctx: &'a ExecutionContext,
        req: Request,
        next: CallHandler<'a>,
    ) -> BoxFuture<'a, Result<Response, HttpException>> {
        Box::pin(async move {
            let started = Instant::now();
            let mut res = next.handle(req).await?;
            let elapsed_ms = started.elapsed().as_millis().to_string();
            if let Ok(val) = axum::http::HeaderValue::from_str(&elapsed_ms) {
                res.headers_mut().insert("x-response-time-ms", val);
            }
            Ok(res)
        })
    }
}
