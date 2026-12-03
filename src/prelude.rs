//! Ergonomic prelude re-exporting the most commonly used `vanta` types, traits, and macros.

pub use crate::{
    app::{CorsOptions, VantaApplication, VantaApplicationContext, VantaFactory, VersioningType},
    di::{
        ContextId, Injectable, Lazy, LazyModuleLoader, LifecycleCallbacks, ModuleRef,
        STATIC_CONTEXT, Scope,
    },
    error::{CoreError, HttpException},
    lifecycle::{
        BeforeApplicationShutdown, BoxFuture, OnApplicationBootstrap, OnApplicationShutdown,
        OnModuleDestroy, OnModuleInit,
    },
    microservice::VantaMicroservice,
    module::{ModuleBuilder, ModuleDefinition, VantaModule},
    pipeline::{
        APP_FILTER, APP_GUARD, APP_INTERCEPTOR, APP_PIPE, ArgumentMetadata, BaseExceptionFilter,
        CallHandler, CanActivate, ExceptionFilter, ExecutionContext, LoggingInterceptor,
        MiddlewareConsumer, MiddlewareNext, MiddlewareRoute, ParamType, ParseIntPipe, PipeTransform,
        Reflector, ValidationPipe, VantaInterceptor, VantaMiddleware,
    },
    router::{
        Body, Controller, FromRouteContext, IntoRouteResult, Param, Query, ReqInject, RouteContext,
        RouteDefinition, RouteMethod, SseSender, SseStream, sse_channel, sse_events,
    },
    tooling::{DiscoveryService, GraphInspector, Repl},
    validation::{Validatable, ValidationError, ValidationModule, Validator, ValidatorOptions},
};
pub use vanta_macros::{Injectable, Validate, controller, module, routes};
