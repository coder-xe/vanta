---
name: vanta-http-feature
description: Implement or fix HTTP features in vanta using modules, controllers, providers, middleware, guards, interceptors, pipes, and exception filters.
---

# vanta HTTP Feature

## Implementation Pattern

For a normal feature:

1. Define provider types and derive `Injectable` when their `Arc<T>` fields should be resolved.
2. Register providers/controllers in `#[module(...)]`.
3. Define the controller with `#[controller("/prefix")]`.
4. Add route attributes such as `#[get("/path")]`, `#[post("/path")]`, `#[put(...)]`, `#[patch(...)]`, or `#[delete(...)]`.
5. Use `#[body]`, `#[param("id")]`, `#[query]`, `#[inject]`, `#[ext]`, or `#[ctx]` for method inputs.
6. Apply enhancers at module, controller, or route scope through the existing macro attributes or runtime APIs.
7. Register middleware with `MiddlewareConsumer::configure` on the module.

## Keep the Pipeline Correct

Do not reimplement request behavior ad hoc in a handler. Preserve:

```text
middleware → guards → interceptors (before) → pipes → handler
→ interceptors (after) → exception filters
```

Apply enhancers at the narrowest required scope:

- global: application configuration or module declarations;
- controller: controller-level macro attributes;
- route: route-level macro attributes.

## Route Validation

Check for:

- duplicate HTTP method and path registrations;
- URI and header/media-type version conflicts;
- global-prefix and prefix exclusions;
- path parameter conversion through pipes;
- JSON/body and query extraction types;
- JSON `HttpException` and filter fallback shapes.

## Tests

Add or update:

- runtime HTTP pipeline tests in `tests/http_pipeline.rs`;
- macro and metadata tests in `tests/macros_and_metadata.rs`;
- proc-macro unit tests in `macros/src/*` when attribute syntax or generated arguments change.

Run:

```powershell
cargo test --test http_pipeline
cargo test --workspace --all-targets
```
