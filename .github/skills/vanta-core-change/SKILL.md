---
name: vanta-core-change
description: Safely change vanta core runtime or proc-macro code for DI, modules, lifecycle, routing, enhancers, scopes, and public exports.
---

# vanta Core Change

## Change Layers

Core changes commonly span two layers:

1. **Macro expansion:** generates module/controller/provider implementation code in `macros/src/`.
2. **Runtime:** stores wrappers and module graph data, resolves dependencies, and builds/executes routes in `src/`.

When changing syntax or public types, update both the proc-macro crate and runtime exports (`src/lib.rs`, `src/prelude.rs`, `src/core.rs`, and the relevant domain `mod.rs`).

## DI and Modules

Before editing:

- classify provider scope as default singleton, request, or transient;
- determine module visibility and export/re-export behavior;
- detect circular dependencies and resolution context;
- identify lifecycle hooks that run during creation or shutdown.

Preserve:

- unexported providers remain inaccessible outside their module;
- global providers are available across modules;
- re-exported modules expose only the providers the module author permits;
- `ContextId` isolates request-scoped resolution;
- instance cleanup occurs for request contexts.

## Lifecycle and Routing

- lifecycle initialization runs in descending topological distance;
- destruction/shutdown runs in reversed order;
- middleware is applied by route matching;
- guards execute global → controller → route;
- interceptors execute in a global/controller/route onion chain;
- pipes execute global → controller → route;
- exception filters execute route → controller → global.

Do not alter one side of a contract without updating tests and `ARCHITECTURE_MAP.md`.

## Validation

Run the smallest relevant test first:

```powershell
cargo test --test di_and_modules
```

For proc-macro changes:

```powershell
cargo test -p vanta-macros
```

For shared changes:

```powershell
cargo fmt --all
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Do not conclude after compilation alone. Use a behavioral test that would fail if the ordering, visibility, scope, or routing rule regressed.
