# Vanta Full Example (`full_app`)

A complete, modular Vanta application exercising all core framework features and ecosystem modules in one place.

## Structure

- `src/app_module.rs` — Root `#[module]` wiring ecosystem modules, feature modules, and `APP_INTERCEPTOR` bindings (`LoggingInterceptor`, `ServerTimingInterceptor`).
- `src/config/mod.rs` — Typed `#[vanta::config(prefix = "APP")]` configuration + `ConfigModule`.
- `src/common/` — Custom `RolesGuard`, `HttpExceptionFilter`, `ServerTimingInterceptor`, and `RequestMarkerMiddleware`.
- `src/cats/` — Feature module with `#[derive(Validate)]` DTOs, `#[derive(Entity)]` + `InMemoryRepository`, `CatsService` (Redis caching, Storage, EventBus, Queue, WsGateway, Throttler, Resilience, Lifecycle hooks), and `CatsController` (`#[controller]`, `#[routes]`, `#[roles]`, pipes, SSE).
- `src/health/mod.rs` — `#[derive(HealthIndicator)]` + `GET /health`.
- `src/jobs/mod.rs` — `EventBus` subscriber, `QueueService` worker, and `SchedulerService` background interval task.
- `tests/full_app_e2e.rs` — End-to-end integration test exercising every endpoint and subsystem.

## Run

```sh
cargo run -p full_app
```

Then visit:
- `http://127.0.0.1:3000/api` — Dynamic Swagger UI
- `http://127.0.0.1:3000/api-json` — OpenAPI 3.1 JSON spec
- `http://127.0.0.1:3000/health` — Health report
- `http://127.0.0.1:3000/cats` — Cats REST & SSE endpoints

## Test

```sh
cargo test -p full_app
```
