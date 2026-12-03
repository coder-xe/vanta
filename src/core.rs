//! Compatibility facade re-exporting runtime types under `vanta::core`.
//!
//! Prefer importing from domain modules (`vanta::app`, `vanta::di`, `vanta::module`,
//! `vanta::pipeline`, `vanta::router`, `vanta::tooling`, `vanta::error`, `vanta::lifecycle`)
//! or `vanta::prelude::*` in new code.

pub use crate::{
    app::{
        ApplicationConfig, CorsOptions, VantaApplication, VantaApplicationContext, VantaFactory,
        VersioningType,
    },
    di::{
        ContextId, Injectable, Injector, Lazy, LazyModuleLoader, LifecycleCallbacks, Module,
        ModuleRef, ModuleToken, STATIC_CONTEXT, Scope, VantaContainer,
    },
    error::{CoreError, HttpException},
    lifecycle::{
        BeforeApplicationShutdown, BoxFuture, OnApplicationBootstrap, OnApplicationShutdown,
        OnModuleDestroy, OnModuleInit,
    },
    microservice::VantaMicroservice,
    module::{DependenciesScanner, ModuleBuilder, ModuleDefinition, VantaModule},
    pipeline::{
        APP_FILTER, APP_GUARD, APP_INTERCEPTOR, APP_PIPE, ArgumentMetadata, BaseExceptionFilter,
        CallHandler, CanActivate, EnhancerEntry, ExceptionFilter, ExecutionContext,
        LoggingInterceptor, MetadataMap, MiddlewareConsumer, MiddlewareNext, MiddlewareRoute,
        ParamType, ParseIntPipe, PipeTransform, Reflector, ValidationPipe, VantaInterceptor,
        VantaMiddleware,
    },
    router::{
        Body, Controller, FromRouteContext, IntoRouteResult, Param, Query, ReqInject, RouteContext,
        RouteDefinition, RouteMethod, SseSender, SseStream, sse_channel, sse_events,
    },
    tooling::{
        DependencyGraph, DiscoveredInstance, DiscoveredModule, DiscoveryService, GraphInspector,
        GraphModuleNode, GraphRouteNode, Repl,
    },
};
pub use vanta_macros::{Injectable, controller, module};
