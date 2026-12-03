use crate::{
    app::config::ApplicationConfig,
    di::{
        module::{Module, ModuleToken},
        scope::ContextId,
    },
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, RwLock},
};

/// Central dependency injection container storing modules, topology distances, and app config.
pub struct VantaContainer {
    modules: RwLock<HashMap<ModuleToken, Arc<Module>>>,
    module_order: RwLock<Vec<ModuleToken>>,
    global_modules: RwLock<HashSet<ModuleToken>>,
    application_config: Arc<ApplicationConfig>,
}

impl VantaContainer {
    pub fn new(application_config: Arc<ApplicationConfig>) -> Self {
        Self {
            modules: RwLock::new(HashMap::new()),
            module_order: RwLock::new(Vec::new()),
            global_modules: RwLock::new(HashSet::new()),
            application_config,
        }
    }

    pub fn application_config(&self) -> &Arc<ApplicationConfig> {
        &self.application_config
    }

    pub fn add_module(&self, module: Arc<Module>) {
        let token = module.token.clone();
        let is_global = module.is_global;
        let mut modules = self.modules.write().unwrap();
        if !modules.contains_key(&token) {
            self.module_order.write().unwrap().push(token.clone());
        }
        modules.insert(token.clone(), module);
        if is_global {
            self.global_modules.write().unwrap().insert(token);
        }
    }

    pub fn get_module(&self, token: &ModuleToken) -> Option<Arc<Module>> {
        self.modules.read().unwrap().get(token).cloned()
    }

    pub fn get_modules_ordered(&self) -> Vec<Arc<Module>> {
        let order = self.module_order.read().unwrap();
        let map = self.modules.read().unwrap();
        order
            .iter()
            .filter_map(|tok| map.get(tok).cloned())
            .collect()
    }

    pub fn add_global_module(&self, token: ModuleToken) {
        self.global_modules.write().unwrap().insert(token);
    }

    /// Links every global module to all registered modules so exported global providers are visible everywhere.
    pub fn bind_global_scope(&self) {
        let globals: Vec<ModuleToken> = self
            .global_modules
            .read()
            .unwrap()
            .iter()
            .cloned()
            .collect();
        for module in self.get_modules_ordered() {
            for global_tok in &globals {
                if &module.token != global_tok {
                    module.add_import(global_tok.clone());
                }
            }
        }
    }

    /// Computes topological BFS distances from the root module.
    /// Non-global modules receive distance from root; global modules keep `usize::MAX`.
    pub fn calculate_modules_distance(&self, root: &ModuleToken) {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        if let Some(root_mod) = self.get_module(root) {
            root_mod.set_distance(0);
            visited.insert(root.clone());
            queue.push_back((root_mod, 0usize));
        }

        while let Some((current, dist)) = queue.pop_front() {
            for import_tok in current.imports() {
                if visited.insert(import_tok.clone())
                    && let Some(imported_mod) = self.get_module(&import_tok)
                {
                    imported_mod.set_distance(dist + 1);
                    queue.push_back((imported_mod, dist + 1));
                }
            }
        }
    }

    /// Disposes per-request instances created under `context_id` after the request finishes.
    pub fn clear_request_context(&self, context_id: ContextId) {
        if context_id.is_static() {
            return;
        }
        for module in self.get_modules_ordered() {
            for wrapper in module.all_wrappers() {
                wrapper.clear_request_instance(context_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RootMod;
    struct MidMod;
    struct LeafMod;
    struct GlobalMod;

    #[test]
    fn calculates_topological_distances_and_keeps_global_at_max() {
        let container = VantaContainer::new(Arc::new(ApplicationConfig::new()));

        let global = Arc::new(Module::new(ModuleToken::of::<GlobalMod>(), "Global", true));
        let leaf = Arc::new(Module::new(ModuleToken::of::<LeafMod>(), "Leaf", false));
        let mid = Arc::new(Module::new(ModuleToken::of::<MidMod>(), "Mid", false));
        let root = Arc::new(Module::new(ModuleToken::of::<RootMod>(), "Root", false));

        mid.add_import(leaf.token.clone());
        root.add_import(mid.token.clone());

        container.add_module(global.clone());
        container.add_module(leaf.clone());
        container.add_module(mid.clone());
        container.add_module(root.clone());

        container.bind_global_scope();
        container.calculate_modules_distance(&root.token);

        assert_eq!(root.distance(), 0);
        assert_eq!(mid.distance(), 1);
        assert_eq!(leaf.distance(), 2);
        assert_eq!(global.distance(), usize::MAX);
    }
}
