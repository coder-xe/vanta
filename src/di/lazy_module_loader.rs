use crate::{
    di::{
        container::VantaContainer,
        injectable::{Injector, ModuleRef},
    },
    error::CoreError,
    module::{DependenciesScanner, ModuleDefinition, VantaModule},
};
use std::sync::Arc;

/// Loads modules lazily on demand after initial bootstrap.
/// Registered automatically in `InternalCoreModule` so any service or controller can inject `Arc<LazyModuleLoader>`.
pub struct LazyModuleLoader {
    container: Arc<VantaContainer>,
    injector: Arc<Injector>,
}

impl LazyModuleLoader {
    pub fn new(container: Arc<VantaContainer>, injector: Arc<Injector>) -> Self {
        Self {
            container,
            injector,
        }
    }

    pub async fn load<M: VantaModule>(&self) -> Result<ModuleRef, CoreError> {
        self.load_definition(M::register()).await
    }

    pub async fn load_definition(&self, def: ModuleDefinition) -> Result<ModuleRef, CoreError> {
        let token = def.token.clone();
        if let Some(existing) = self.container.get_module(&token) {
            return Ok(ModuleRef::new(
                self.container.clone(),
                existing,
                self.injector.clone(),
            ));
        }

        let scanner =
            DependenciesScanner::with_injector(self.container.clone(), self.injector.clone());
        let added_tokens = scanner.scan_lazy(def)?;

        for tok in &added_tokens {
            if let Some(module) = self.container.get_module(tok) {
                for provider in module.providers_ordered() {
                    self.injector
                        .load_instance(&provider, &module, &self.container)
                        .await?;
                }
                for controller in module.controllers() {
                    self.injector
                        .load_instance(&controller, &module, &self.container)
                        .await?;
                }
                for wrapper in module.all_wrappers() {
                    wrapper.run_on_module_init().await?;
                }
                for wrapper in module.all_wrappers() {
                    wrapper.run_on_app_bootstrap().await?;
                }
            }
        }

        let module = self
            .container
            .get_module(&token)
            .ok_or_else(|| CoreError::UnknownModule("LazyModule".to_string()))?;

        Ok(ModuleRef::new(
            self.container.clone(),
            module,
            self.injector.clone(),
        ))
    }
}
