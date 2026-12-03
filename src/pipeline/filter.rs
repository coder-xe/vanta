use crate::{error::HttpException, lifecycle::BoxFuture, pipeline::ExecutionContext};
use axum::response::{IntoResponse, Response};

/// Exception filter contract handling `HttpException`s raised in guards, interceptors, pipes, or handlers.
pub trait ExceptionFilter: Send + Sync {
    fn catch<'a>(
        &'a self,
        exception: &'a HttpException,
        ctx: &'a ExecutionContext,
    ) -> BoxFuture<'a, Option<Response>>;
}

/// Default exception filter converting `HttpException` to JSON `{ statusCode, message, error }`.
pub struct BaseExceptionFilter;

impl BaseExceptionFilter {
    pub fn handle(exception: HttpException) -> Response {
        exception.into_response()
    }
}
