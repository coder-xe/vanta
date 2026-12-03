//! HTTP routing, typed extractors, request execution pipeline, and Server-Sent Events (SSE).

pub mod context;
pub mod controller;
pub mod exceptions_handler;
pub mod execution_context;
pub mod path_factory;
pub mod resolver;
pub mod sse;

pub use context::{Body, FromRouteContext, IntoRouteResult, Param, Query, ReqInject, RouteContext};
pub use controller::{
    Controller, ControllerRegistration, RouteDefinition, RouteHandlerFn, RouteMethod,
};
pub use exceptions_handler::ExceptionsHandler;
pub use execution_context::RouterExecutionContext;
pub use path_factory::RoutePathFactory;
pub use resolver::RoutesResolver;
pub use sse::{SseSender, SseStream, sse_channel, sse_events};
