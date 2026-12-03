use std::time::Instant;

use axum::{extract::Request, http::HeaderValue, response::Response};
use vanta::prelude::*;
use vanta::server_timing::ServerTiming;

/// Interceptor attaching a standard `Server-Timing` header to every HTTP response.
#[derive(Injectable, Default, Clone, Copy)]
pub struct ServerTimingInterceptor;

impl VantaInterceptor for ServerTimingInterceptor {
    fn intercept<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        req: Request,
        next: CallHandler<'a>,
    ) -> BoxFuture<'a, Result<Response, HttpException>> {
        Box::pin(async move {
            let started = Instant::now();
            let mut res = next.handle(req).await?;

            let mut timing = ServerTiming::new();
            timing.record(
                "handler",
                Some(started.elapsed()),
                Some(ctx.handler().to_string()),
            );
            if let Ok(val) = HeaderValue::from_str(&timing.to_header_value()) {
                res.headers_mut().insert("server-timing", val);
            }
            Ok(res)
        })
    }
}
