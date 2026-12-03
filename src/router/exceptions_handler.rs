use crate::{
    error::HttpException,
    pipeline::{BaseExceptionFilter, ExceptionFilter, ExecutionContext},
};
use axum::response::Response;
use std::sync::Arc;

/// Dispatches thrown `HttpException`s through custom filters (most specific first) or `BaseExceptionFilter`.
#[derive(Clone, Default)]
pub struct ExceptionsHandler {
    filters: Vec<Arc<dyn ExceptionFilter>>,
}

impl ExceptionsHandler {
    /// Creates an `ExceptionsHandler` with filters ordered `[...route, ...controller, ...global]`.
    pub fn new(filters: Vec<Arc<dyn ExceptionFilter>>) -> Self {
        Self { filters }
    }

    pub async fn handle(&self, exception: HttpException, ctx: &ExecutionContext) -> Response {
        for filter in &self.filters {
            if let Some(response) = filter.catch(&exception, ctx).await {
                return response;
            }
        }
        BaseExceptionFilter::handle(exception)
    }
}
