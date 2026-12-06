# Vanta

<div align="center">
  <img src="./Vanta.png" alt="Vanta" width="640" />

  <p>
    <img src="https://img.shields.io/badge/status-beta-8b3dff?style=flat-square" alt="Status: Beta" />
    <img src="https://img.shields.io/badge/rust-2026-4a3aff?style=flat-square" alt="Rust 2026" />
    <img src="https://img.shields.io/badge/license-MIT-6c2bff?style=flat-square" alt="License: MIT" />
  </p>

  <p><strong>A modular, NestJS-inspired web framework and dependency injection runtime built on Axum.</strong></p>

  <p>
    <em>Currently in Beta (<code>v0.1.0</code>) &mdash; APIs are actively evolving ahead of <code>1.0.0</code>.</em>
  </p>
</div>

Vanta gives Rust backend teams a structured, batteries-included architecture without sacrificing Axum's performance, Tower ecosystem, or Rust's type safety. Organize your application into encapsulated modules, wire dependencies declaratively, and compose cross-cutting request pipelines—from a single-file API to multi-module services.

## Why Vanta?

- **Encapsulated Modules & DI** — Group controllers and services into `#[module]` boundaries with explicit imports, exports, and singleton, request, or transient scopes.
- **Composable Request Pipeline** — Layer middleware, guards, interceptors, pipes, and exception filters globally, per-controller, or per-route.
- **Batteries Included** — Built-in modules for typed config, `class-validator`-style DTO validation (`#[derive(Validate)]`), SeaORM, Redis, storage, events, queues, scheduling, WebSockets, dynamic OpenAPI (`/api`), health checks, and resilience.
- **Axum at the Core** — Call `app.into_router().await` at any time to get a standard `axum::Router` and compose seamlessly with existing Tower layers.
- **Full Lifecycle & Tooling** — Deterministic startup/shutdown hooks, standalone DI contexts, microservices, runtime graph inspection, and an interactive REPL.

### When to choose Vanta

Choose Vanta when your service has multiple domains, shared dependencies, or cross-cutting auth, validation, and observability rules that benefit from a consistent architecture. If you only need two or three standalone handlers, plain Axum is lighter; when your codebase grows, Vanta keeps every module predictable and testable.

## Core Features

| Area | Available |
| --- | --- |
| Modules | Imports, exports, re-exports, global modules, dynamic definitions |
| Dependency injection | `#[derive(Injectable)]`, `Arc<T>`, `Lazy<T>`, `Scope::Default`, `Scope::Request`, `Scope::Transient` |
| HTTP | Controllers and `GET`, `POST`, `PUT`, `PATCH`, `DELETE` routes |
| Parameters | `#[param]`, `#[query]`, `#[body]`, `#[inject]`, `Param<T>`, `Query<T>`, `Body<T>`, `ReqInject<T>` |
| Pipeline | Middleware, guards, interceptors, pipes, exception filters |
| Metadata | `#[roles]`, `#[meta]`, and `Reflector` |
| Configuration | Global prefixes, CORS, URI/header/media-type versioning |
| Streaming | Server-sent events through `sse_events` and `sse_channel` |
| Validation | `#[derive(Validate)]`, `Validator`, `ValidationPipe::for_dto::<T>()`, sync/async constraints |
| Configuration | `ConfigModule`, `ConfigService`, `.env` loading, `#[vanta::config(prefix = "...")]` |
| Data & Storage | `DatabaseModule`, `SeaOrmModule` (`#[derive(Entity)]`), `RedisModule`, `StorageModule` |
| Messaging & Jobs | `EventsModule` (`EventBus`), `QueueModule`, `ScheduleModule`, `WsModule` (`WsGateway`) |
| OpenAPI & HTTP | Dynamic `OpenApiModule` (`/api` Swagger UI & `/api-json`), `StaticFilesModule`, `ServerTiming`, `ThrottlerModule` |
| Observability & Resilience | `HealthModule` (`#[derive(HealthIndicator)]`), `TelemetryModule`, `ResilienceModule` (`CircuitBreaker`, `#[resilient]`) |
| Runtime | HTTP applications, microservices, standalone DI contexts |
| Tooling | Discovery service, dependency graph inspector, and REPL |
| Lifecycle | Module init/destroy and application bootstrap/shutdown hooks |

## Quick Start

Vanta applications are made from modules, providers, and controllers. The workspace currently targets Vanta `0.1.0`, Axum `0.8`, and Tokio `1`. If you are using a published Vanta package, add these dependencies to your `Cargo.toml`:

```toml
[dependencies]
vanta = "0.1.0"
axum = "0.8"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

For development against a local checkout, replace the `vanta` version with a path dependency, for example `vanta = { path = "../vanta" }`.

Create a service, expose it through a controller, and register both in the root module:

```rust
use axum::Json;
use std::sync::Arc;
use vanta::prelude::*;

#[derive(Injectable)]
pub struct AppService;

impl AppService {
    pub fn hello(&self) -> &'static str {
        "Hello from Vanta!"
    }
}

#[controller("/")]
pub struct AppController {
    service: Arc<AppService>,
}

#[routes]
impl AppController {
    #[get("/")]
    async fn index(&self) -> Json<&'static str> {
        Json(self.service.hello())
    }
}

#[module(
    providers = [AppService],
    controllers = [AppController]
)]
pub struct AppModule;

#[tokio::main]
async fn main() -> Result<(), CoreError> {
    let mut app = VantaFactory::create::<AppModule>().await?;
    app.listen("127.0.0.1:3000").await
}
```

Save this as `src/main.rs`, run `cargo run`, and open `http://127.0.0.1:3000/`. The service is injected into the controller; Vanta builds the module graph and registers the route when the application starts.

For a request-only setup, initialize the router and use it as an Axum-compatible router:

```rust
let mut app = VantaFactory::create::<AppModule>().await?;
let router = app.into_router().await?;
```

## Modules

Modules are the unit of organization in Vanta. A module declares which providers and controllers it owns, which modules it imports, and which providers it exposes.

```rust
#[derive(Injectable)]
pub struct Database;

#[derive(Injectable)]
pub struct UsersService {
    database: Arc<Database>,
}

#[module(
    providers = [Database, UsersService],
    exports = [UsersService]
)]
pub struct UsersModule;

#[module(
    imports = [UsersModule],
    controllers = [AppController]
)]
pub struct AppModule;
```

Use `ModuleBuilder` when modules need to be assembled programmatically:

```rust
use vanta::prelude::*;

struct UsersModule;

impl VantaModule for UsersModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .provider::<UsersService>()
            .export::<UsersService>()
            .build()
    }
}
```

A provider is private to its module unless it is exported. Providers in global modules can be resolved by other modules.

## Controllers and Routes

Controllers combine a URL prefix with strongly typed route methods.

```rust
#[derive(Deserialize)]
pub struct CreateUserDto {
    pub name: String,
}

#[controller("/users")]
pub struct UsersController {
    users: Arc<UsersService>,
}

#[routes]
impl UsersController {
    #[get("/:id")]
    async fn find_one(&self, #[param("id")] id: u64) -> Json<serde_json::Value> {
        Json(serde_json::json!({ "id": id }))
    }

    #[post]
    async fn create(&self, #[body] dto: CreateUserDto) -> Json<serde_json::Value> {
        Json(serde_json::json!({ "name": dto.name }))
    }
}
```

Macros and typed route extractors can also be used directly in route definitions:

```rust
RouteDefinition::typed(
    RouteMethod::Post,
    "/",
    "create",
    |Body(dto): Body<CreateUserDto>| async move {
        Json(serde_json::json!({ "name": dto.name }))
    },
);
```

Supported route attributes include `#[get]`, `#[post]`, `#[put]`, `#[patch]`, `#[delete]`, `#[param]`, `#[query]`, `#[body]`, and `#[inject]`.

## Dependency Injection

Most providers are declared with `#[derive(Injectable)]`. Fields of type `Arc<T>` are resolved by Vanta; other constructor values can be supplied through attributes.

```rust
#[derive(Injectable)]
pub struct GreetingService {
    #[inject("Hello".to_string())]
    greeting: String,
}

#[derive(Injectable)]
#[scope(Request)]
pub struct RequestAudit;

#[derive(Injectable)]
pub struct UsersService {
    greeting: Arc<GreetingService>,
    audit: Lazy<RequestAudit>,
}
```

Provider scopes:

| Scope | Lifetime |
| --- | --- |
| `Scope::Default` | One shared instance for the application |
| `Scope::Request` | One instance per incoming request |
| `Scope::Transient` | A fresh instance for every resolution |

Resolve a scoped provider for a request through `RouteContext::resolve::<T>()`, or resolve manually with a `ContextId`.

## Middleware and the Request Pipeline

Vanta applies request concerns in a predictable pipeline:

```text
Middleware -> Guards -> Interceptors (before) -> Pipes -> Handler -> Interceptors (after) -> Exception filters
```

Configure middleware for a controller or route scope:

```rust
impl UsersModule {
    pub fn configure(consumer: &mut MiddlewareConsumer) {
        consumer
            .apply_provider::<RequestLogger>()
            .for_controller::<UsersController>()
            .exclude("/users/health");
    }
}
```

Add application-wide behavior through the application instance:

```rust
app.use_global_guard(AdminGuard);
app.use_global_interceptor(TimingInterceptor);
app.use_global_pipe(ParseIntPipe);
app.use_global_filter(BaseExceptionFilter);
app.use_middleware(RequestLoggerMiddleware);
app.enable_cors_default();
```

Or declare module-level enhancers with NestJS-style `APP_GUARD`, `APP_INTERCEPTOR`, `APP_PIPE`, and `APP_FILTER` tokens inside `#[module(providers = [...])]`:

```rust
#[module(
    providers = [
        UsersService,
        { provide: APP_INTERCEPTOR, useClass: LoggingInterceptor },
        { provide: APP_PIPE, useValue: ValidationPipe::new().for_dto::<CreateUserDto>() },
    ],
    controllers = [UsersController],
)]
pub struct AppModule;
```

## Guards and Metadata

Guards can inspect route metadata and request state through `ExecutionContext`.

```rust
#[derive(Injectable)]
pub struct RoleGuard {
    reflector: Arc<Reflector>,
}

impl CanActivate for RoleGuard {
    fn can_activate<'a>(
        &'a self,
        ctx: &'a mut ExecutionContext,
    ) -> BoxFuture<'a, Result<bool, HttpException>> {
        Box::pin(async move {
            let roles = Reflector::get_all_and_override::<Vec<String>>("roles", ctx);
            Ok(roles.map(|roles| !roles.is_empty()).unwrap_or(true))
        })
    }
}

#[controller("/users")]
#[use_guard_providers(RoleGuard)]
impl UsersController {
    #[get("/:id")]
    #[roles("admin")]
    async fn find_one(&self, #[param("id")] id: u64) -> Json<serde_json::Value> {
        Json(serde_json::json!({ "id": id }))
    }
}
```

Use `#[meta("key", value)]` for custom metadata and `Reflector` to read route, controller, or merged metadata.

## API Configuration

Set a global prefix:

```rust
app.set_global_prefix("/api");
app.set_global_prefix_with_excludes("/api", vec!["/health".to_string()]);
```

Enable URI, header, or media-type versioning:

```rust
app.enable_versioning(VersioningType::uri_with_default("1"));
app.enable_versioning(VersioningType::header("X-Api-Version"));
app.enable_versioning(VersioningType::media_type("application/vnd.vanta"));
```

Enable CORS:

```rust
app.enable_cors(CorsOptions::permissive());
```

## Lifecycle Hooks

Providers and modules can participate in application lifecycle events:

```rust
#[derive(Injectable)]
#[hooks(on_module_init, on_app_bootstrap, on_app_shutdown)]
pub struct CacheService;

impl OnModuleInit for CacheService {
    fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async {
            println!("Cache initialized");
            Ok(())
        })
    }
}

impl OnApplicationShutdown for CacheService {
    fn on_application_shutdown(
        &self,
        _signal: Option<&str>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async {
            println!("Cache closed");
            Ok(())
        })
    }
}
```

Enable graceful shutdown hooks before listening:

```rust
let mut app = VantaFactory::create::<AppModule>().await?;
app.enable_shutdown_hooks();
app.listen("127.0.0.1:3000").await?;
```

The shutdown path runs on `SIGINT` and closes modules through their lifecycle hooks.

## Server-Sent Events

Expose a finite SSE response directly from a route:

```rust
use vanta::prelude::*;

#[controller("/events")]
impl EventsController {
    #[get]
    async fn stream(&self) -> axum::response::Response {
        sse_events(vec![
            (Some("connected".to_string()), serde_json::json!({ "ok": true })),
            (Some("ready".to_string()), serde_json::json!({ "status": "ready" })),
        ])
    }
}
```

Use `sse_channel(buffer_size)` for live streaming. It returns an `SseSender` and an Axum response that can be returned from a route.

## Application Modes

Vanta supports more than HTTP servers:

```rust
// HTTP application
let mut app = VantaFactory::create::<AppModule>().await?;

// Standalone dependency-injection context
let ctx = VantaFactory::create_application_context::<AppModule>().await?;

// Microservice runtime
let microservice = VantaFactory::create_microservice::<AppModule>().await?;
```

For HTTP applications, `into_router()` exposes the underlying Axum router and `listen()` starts the Tokio server.

## Runtime Tooling

Inspect the resolved module and provider graph:

```rust
let app = VantaFactory::create::<AppModule>().await?;
let graph = app.inspect_graph();

let discovery = DiscoveryService::new(app.context().container().clone());
let output = Repl::eval(app.context(), "routes");
```

Graph inspection and discovery make it easier to understand module relationships, providers, exports, and controllers at runtime.

## Validation (`class-validator` in Rust)

Vanta includes `vanta::validation` and `#[derive(Validate)]` for declarative DTO validation:

```rust
use serde::{Deserialize, Serialize};
use vanta::prelude::*;

#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct CreateCatDto {
    #[validate(is_string, min_length = 2)]
    pub name: String,
    #[validate(is_int, min = 0)]
    pub age: i32,
    #[validate(is_optional, is_email)]
    pub owner_email: Option<String>,
}

// Register globally with ValidationPipe
app.use_global_pipe(
    ValidationPipe::new()
        .for_dto::<CreateCatDto>()
        .whitelist(["name", "age", "owner_email"])
        .forbid_non_whitelisted(),
);
```

## Dynamic OpenAPI (Swagger)

Import `OpenApiModule` to automatically discover all registered controllers and routes via `DiscoveryService` and serve `GET /api` (Swagger UI) and `GET /api-json` (OpenAPI 3.1 JSON):

```rust
use vanta::openapi::OpenApiModule;
use vanta::prelude::*;

#[module(
    imports = [OpenApiModule],
    controllers = [UsersController],
)]
pub struct AppModule;
```

## Built-in Ecosystem Modules

- **Configuration**: `ConfigModule`, `ConfigService`, `.env` loading, `#[vanta::config(prefix = "...")]`
- **Data & Storage**: `DatabaseModule`, `SeaOrmModule` (`#[derive(Entity)]`, `InMemoryRepository`), `RedisModule`, `StorageModule`
- **Messaging & Jobs**: `EventsModule` (`EventBus`), `QueueModule` (`QueueService`), `ScheduleModule` (`SchedulerService`), `WsModule` (`WsGateway`)
- **HTTP & API**: `OpenApiModule`, `StaticFilesModule`, `ServerTiming`, `ThrottlerModule`
- **Observability & Resilience**: `HealthModule` (`#[derive(HealthIndicator)]`), `TelemetryModule`, `ResilienceModule` (`CircuitBreaker`, `#[resilient]`)

## Testing

Run the complete workspace suite:

```sh
cargo test --workspace --all-targets
```

Run Clippy with warnings treated as errors:

```sh
cargo clippy --workspace --all-targets -- -D warnings
```

Run the example app:

```sh
cargo run --example users_api
```

## Benchmark

Measured against `examples/full_app` (`vanta-full-app:latest`, release build) running in a 2-core Docker container (`--cpus="2"`) on `GET /api` with `50` concurrent connections over `10s` (see [BENCHMARK.md](BENCHMARK.md) for details):

| Tool | Mode | Throughput | Total Requests | Avg | p50 | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `oha` | HTTP keep-alive | `19,998.13 req/s` | `200,003` (`100%` 200 OK) | `2.50 ms` | `2.32 ms` | `4.41 ms` | `6.08 ms` |
| Python `urllib` | New TCP per req | `2,473.9 req/s` | `24,784` (`0` errors) | `20.02 ms` | `19.56 ms` | `23.37 ms` | `27.49 ms` |

## Status

Vanta is currently in **Beta** (`0.1.0-beta`). It is being actively developed for modular server applications with Axum as the HTTP foundation. APIs may still change between minor releases before `1.0.0`; evaluate the current implementation and your project's operational requirements before adopting it for production.

## License

Licensed under the [MIT License](Cargo.toml).
