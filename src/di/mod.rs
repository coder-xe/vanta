//! Dependency injection container, module graph storage, scopes, and provider resolution.

pub mod container;
pub mod injectable;
pub mod instance_loader;
pub mod instance_wrapper;
pub mod lazy_module_loader;
pub mod module;
pub mod scope;

pub use container::VantaContainer;
pub use injectable::{Injectable, Injector, Lazy, ModuleRef};
pub use instance_loader::InstanceLoader;
pub use instance_wrapper::{InstanceWrapper, LifecycleCallbacks, ProviderFactory};
pub use lazy_module_loader::LazyModuleLoader;
pub use module::{Module, ModuleToken};
pub use scope::{ContextId, STATIC_CONTEXT, Scope};
