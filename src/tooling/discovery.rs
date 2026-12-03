use crate::di::{Scope, VantaContainer};
use serde::Serialize;
use std::sync::Arc;

/// Metadata summary of a registered provider or controller discovered at runtime.
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredInstance {
    pub module_name: &'static str,
    pub name: &'static str,
    pub scope: &'static str,
    pub is_instantiated: bool,
}

/// Metadata summary of a registered module.
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredModule {
    pub name: &'static str,
    pub is_global: bool,
    pub distance: usize,
    pub provider_count: usize,
    pub controller_count: usize,
}

/// Runtime discovery service automatically registered in `InternalCoreModule`.
pub struct DiscoveryService {
    container: Arc<VantaContainer>,
}

impl DiscoveryService {
    pub fn new(container: Arc<VantaContainer>) -> Self {
        Self { container }
    }

    pub fn container(&self) -> &Arc<VantaContainer> {
        &self.container
    }

    pub fn get_modules(&self) -> Vec<DiscoveredModule> {
        self.container
            .get_modules_ordered()
            .into_iter()
            .map(|m| DiscoveredModule {
                name: m.name,
                is_global: m.is_global,
                distance: m.distance(),
                provider_count: m.providers_ordered().len(),
                controller_count: m.controllers().len(),
            })
            .collect()
    }

    pub fn get_providers(&self) -> Vec<DiscoveredInstance> {
        let mut items = Vec::new();
        for module in self.container.get_modules_ordered() {
            for wrapper in module.providers_ordered() {
                items.push(DiscoveredInstance {
                    module_name: module.name,
                    name: wrapper.name,
                    scope: scope_label(wrapper.scope),
                    is_instantiated: wrapper.get_static_instance().is_some(),
                });
            }
        }
        items
    }

    pub fn get_controllers(&self) -> Vec<DiscoveredInstance> {
        let mut items = Vec::new();
        for module in self.container.get_modules_ordered() {
            for wrapper in module.controllers() {
                items.push(DiscoveredInstance {
                    module_name: module.name,
                    name: wrapper.name,
                    scope: scope_label(wrapper.scope),
                    is_instantiated: wrapper.get_static_instance().is_some(),
                });
            }
        }
        items
    }
}

fn scope_label(scope: Scope) -> &'static str {
    match scope {
        Scope::Default => "DEFAULT",
        Scope::Request => "REQUEST",
        Scope::Transient => "TRANSIENT",
    }
}
