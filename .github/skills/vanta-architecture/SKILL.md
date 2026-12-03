---
name: vanta-architecture
description: Explore and explain the vanta Rust/Axum implementation. Use for architecture questions, component tracing, startup flow, DI behavior, routing, or lifecycle hooks.
---

# vanta Architecture

## Start From Facts

Use the repository and tests as evidence. Read [../../../ARCHITECTURE_MAP.md](../../../ARCHITECTURE_MAP.md) before answering or changing code.

## Trace the Relevant Subsystem

- **Bootstrap & app runtime:** `src/app/factory.rs`, `src/app/application.rs`, `src/app/context.rs`, `src/app/config.rs`
- **Module declarations & scanning:** `src/module/builder.rs`, `src/module/scanner.rs`
- **Container and module graph:** `src/di/container.rs`, `src/di/module.rs`
- **Provider resolution:** `src/di/injectable.rs`, `src/di/instance_loader.rs`, `src/di/lazy_module_loader.rs`
- **Scopes & wrapper lifecycle:** `src/di/scope.rs`, `src/di/instance_wrapper.rs`
- **Route resolution:** `src/router/resolver.rs`, `src/router/path_factory.rs`, `src/router/controller.rs`
- **Request execution:** `src/router/execution_context.rs`, `src/router/context.rs`, `src/router/exceptions_handler.rs`
- **Enhancers & middleware:** `src/pipeline/{mod,context,guard,interceptor,pipe,filter,middleware}.rs`
- **Lifecycle & errors:** `src/lifecycle.rs`, `src/error.rs`
- **Tooling:** `src/tooling/{discovery,inspector,repl}.rs`
- **Proc macros:** `macros/src/{lib,enhancers,module,controller,injectable}.rs`

## Core Component Roles

- `VantaFactory` → application bootstrap
- `VantaContainer` and `Module` → module graph
- `Injector`/`ModuleRef` → provider lookup and encapsulation
- `RoutesResolver` → router exploration
- `RouterExecutionContext` → request pipeline
- `Reflector` and metadata maps → attribute metadata
- `GraphInspector`/`DiscoveryService` → runtime introspection

## Answer Requirements

For architecture explanations:

1. State the entry point.
2. Trace data/control flow through concrete files.
3. Mention relevant scope, lifecycle, encapsulation, or exception behavior.
4. Distinguish declared behavior from only a test or example demonstration.
5. Provide file and symbol references for follow-up work.
