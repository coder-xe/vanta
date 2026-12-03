//! # vanta
//!
//! A modular dependency injection and Axum web runtime for Rust, providing
//! provider scopes, lifecycle hooks, HTTP routing, guards, interceptors,
//! pipes, exception filters, middleware, versioning, SSE, microservices, and
//! runtime graph inspection.
//!
//! ## Module Overview
//!
//! - [`app`]: Application factory, configuration, HTTP runtime, and standalone context.
//! - [`di`]: Dependency injection container, module storage, scopes, and provider resolution.
//! - [`mod@module`]: Module declarations, [`module::ModuleBuilder`], and dependency graph scanner.
//! - [`pipeline`]: Guards, interceptors, pipes, exception filters, middleware, and metadata reflection.
//! - [`router`]: Controllers, route definitions, typed extractors, path builder, and SSE helpers.
//! - [`lifecycle`]: Module initialization and graceful shutdown hook traits.
//! - [`error`]: [`error::CoreError`] and [`error::HttpException`].
//! - [`microservice`]: Standalone message/event-pattern microservice runtime.
//! - [`tooling`]: [`tooling::DiscoveryService`], [`tooling::GraphInspector`], and interactive [`tooling::Repl`].
//! - [`prelude`]: Common traits, macros, and types for convenient wildcard imports.

extern crate self as vanta;

pub use axum;
pub use serde_json;
pub use vanta_macros::{
    Entity, HealthIndicator, Injectable, Validate, config, controller, module, resilient, routes,
};

pub mod app;
pub mod config;
pub mod core;
pub mod database;
pub mod di;
pub mod error;
pub mod events;
pub mod health;
pub mod lifecycle;
pub mod microservice;
pub mod module;
pub mod openapi;
pub mod opentelemetry;
pub mod pipeline;
pub mod prelude;
pub mod queue;
pub mod redis;
pub mod resilience;
pub mod router;
pub mod schedule;
pub mod seaorm;
pub mod server_timing;
pub mod static_files;
pub mod storage;
pub mod throttler;
pub mod tooling;
pub mod validation;
pub mod ws;

pub use app::{VantaApplication, VantaApplicationContext, VantaFactory};
