//! Procedural macros for `vanta` (`#[derive(Injectable)]`, `#[controller]`, `#[module]`).

mod config;
mod controller;
mod enhancers;
mod health;
mod injectable;
mod module;
mod resilience;
mod seaorm;
mod swagger;
mod validate;

use proc_macro::TokenStream;
use syn::{DeriveInput, Item, ItemFn, ItemImpl, ItemStruct, parse_macro_input};

/// Derives `vanta::di::Injectable` (`vanta::core::Injectable`) for a provider, controller, or middleware struct.
///
/// Fields of type `Arc<T>` are resolved from the DI container automatically.
/// `Lazy<T>` fields resolve lazily on first `.get().await`.
/// Non-DI fields can use `#[inject(default)]` or `#[inject(expr)]`.
#[proc_macro_derive(Injectable, attributes(scope, hooks, inject))]
pub fn derive_injectable(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as DeriveInput);
    injectable::expand_derive_injectable(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Marks a `struct` as an injectable controller (`Injectable`) or an `impl` block as an HTTP controller (`Controller`).
#[proc_macro_attribute]
pub fn controller(attr: TokenStream, item: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(item as Item);
    match parsed {
        Item::Impl(item_impl) => controller::expand_controller(attr.into(), item_impl),
        Item::Struct(item_struct) => controller::expand_controller_struct(attr.into(), item_struct),
        other => Err(syn::Error::new_spanned(
            other,
            "#[controller] can only be applied to a struct or an impl block",
        )),
    }
    .unwrap_or_else(syn::Error::into_compile_error)
    .into()
}

/// Marks an `impl` block as the routes for a `#[controller]` struct.
#[proc_macro_attribute]
pub fn routes(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(item as ItemImpl);
    controller::expand_routes(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Marks a struct as a module and implements `VantaModule`.
#[proc_macro_attribute]
pub fn module(attr: TokenStream, item: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(item as ItemStruct);
    module::expand_module(attr.into(), parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Generates `vanta::config::Config` for a typed configuration struct.
#[proc_macro_attribute]
pub fn config(attr: TokenStream, item: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(item as DeriveInput);
    config::expand_config(attr.into(), parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `vanta::seaorm::Entity` for a struct.
#[proc_macro_derive(Entity, attributes(seaorm))]
pub fn derive_entity(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as DeriveInput);
    seaorm::expand_derive_entity(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `vanta::health::HealthIndicator` for a struct.
#[proc_macro_derive(HealthIndicator)]
pub fn derive_health_indicator(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as DeriveInput);
    health::expand_derive_health_indicator(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Marks an async function as resilient.
#[proc_macro_attribute]
pub fn resilient(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(item as ItemFn);
    resilience::expand_resilient(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `vanta::validation::Validatable` for a DTO struct (`class-validator` rules).
#[proc_macro_derive(Validate, attributes(validate))]
pub fn derive_validate(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as DeriveInput);
    validate::expand_derive_validate(parsed)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
