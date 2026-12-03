//! Runtime discovery, graph inspection, and interactive REPL tooling.

pub mod discovery;
pub mod inspector;
pub mod repl;

pub use discovery::{DiscoveredInstance, DiscoveredModule, DiscoveryService};
pub use inspector::{DependencyGraph, GraphInspector, GraphModuleNode, GraphRouteNode};
pub use repl::Repl;
