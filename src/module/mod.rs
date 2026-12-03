//! Module declarations, builder APIs, and dependency graph scanning.

pub mod builder;
pub mod scanner;

pub use builder::{GlobalEnhancer, ModuleBuilder, ModuleDefinition, VantaModule};
pub use scanner::DependenciesScanner;
