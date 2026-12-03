use crate::{
    di::{Injector, LazyModuleLoader, Module, ModuleToken, VantaContainer},
    error::CoreError,
    module::builder::{GlobalEnhancer, ModuleBuilder, ModuleDefinition},
    pipeline::Reflector,
    tooling::discovery::DiscoveryService,
};
use std::sync::Arc;

/// Scans the module graph, populates `VantaContainer`, computes topology distances, and binds global scope.
pub struct DependenciesScanner {
    container: Arc<VantaContainer>,
    injector: Arc<Injector>,
}

/// Internal global core module registering built-in framework providers (`Reflector`, `DiscoveryService`, `LazyModuleLoader`).
struct InternalCoreModule;

impl DependenciesScanner {
    pub fn new(container: Arc<VantaContainer>) -> Self {
        Self {
            container,
            injector: Arc::new(Injector::new()),
        }
    }

    pub fn with_injector(container: Arc<VantaContainer>, injector: Arc<Injector>) -> Self {
        Self {
            container,
            injector,
        }
    }

    pub fn scan(&self, root_module: ModuleDefinition) -> Result<ModuleToken, CoreError> {
        let mut visiting = Vec::new();
        let mut added = Vec::new();
        self.register_core_module(&mut visiting, &mut added)?;
        let root_token = root_module.token.clone();
        self.scan_module(root_module, &mut visiting, &mut added)?;
        self.container.calculate_modules_distance(&root_token);
        self.container.bind_global_scope();
        Ok(root_token)
    }

    pub(crate) fn scan_lazy(
        &self,
        module_def: ModuleDefinition,
    ) -> Result<Vec<ModuleToken>, CoreError> {
        let mut visiting = Vec::new();
        let mut added = Vec::new();
        self.scan_module(module_def, &mut visiting, &mut added)?;
        self.container.bind_global_scope();
        Ok(added)
    }

    fn register_core_module(
        &self,
        visiting: &mut Vec<(ModuleToken, &'static str)>,
        added: &mut Vec<ModuleToken>,
    ) -> Result<(), CoreError> {
        let core_def = ModuleBuilder::for_module::<InternalCoreModule>()
            .global()
            .value_provider(Reflector::new())
            .value_provider(DiscoveryService::new(self.container.clone()))
            .value_provider(LazyModuleLoader::new(
                self.container.clone(),
                self.injector.clone(),
            ))
            .export::<Reflector>()
            .export::<DiscoveryService>()
            .export::<LazyModuleLoader>()
            .build();
        self.scan_module(core_def, visiting, added)
    }

    fn scan_module(
        &self,
        def: ModuleDefinition,
        visiting: &mut Vec<(ModuleToken, &'static str)>,
        added: &mut Vec<ModuleToken>,
    ) -> Result<(), CoreError> {
        if visiting.iter().any(|(tok, _)| tok == &def.token) {
            let mut chain: Vec<&str> = visiting.iter().map(|(_, n)| *n).collect();
            chain.push(def.name);
            return Err(CoreError::CircularDependency {
                chain: chain.join(" -> "),
            });
        }

        if self.container.get_module(&def.token).is_some() {
            return Ok(());
        }

        visiting.push((def.token.clone(), def.name));

        let module = Arc::new(Module::new(def.token.clone(), def.name, def.is_global));

        for import_def in def.imports {
            module.add_import(import_def.token.clone());
            self.scan_module(import_def, visiting, added)?;
        }

        for provider in def.providers {
            module.add_provider(provider);
        }

        for export_id in def.exports {
            module.add_export(export_id);
        }

        for exported_mod in def.exported_modules {
            module.add_exported_module(exported_mod);
        }

        for (wrapper, reg) in def.controllers {
            module.add_controller(wrapper, reg);
        }

        module.add_middlewares(def.middlewares);

        let app_config = self.container.application_config();
        let mod_tok = Some(def.token);
        for enhancer in def.global_enhancers {
            match enhancer {
                GlobalEnhancer::Guard(g) => app_config.add_global_guard_entry(mod_tok.clone(), g),
                GlobalEnhancer::Interceptor(i) => {
                    app_config.add_global_interceptor_entry(mod_tok.clone(), i)
                }
                GlobalEnhancer::Pipe(p) => app_config.add_global_pipe_entry(mod_tok.clone(), p),
                GlobalEnhancer::Filter(f) => app_config.add_global_filter_entry(mod_tok.clone(), f),
            }
        }

        let token_copy = module.token.clone();
        self.container.add_module(module);
        added.push(token_copy);
        visiting.pop();
        Ok(())
    }
}
