use crate::{
    di::{ContextId, Injector, Module, ModuleRef, ModuleToken, VantaContainer},
    error::CoreError,
};
use std::{cmp::Reverse, sync::Arc};

/// Standalone DI application context.
pub struct VantaApplicationContext {
    container: Arc<VantaContainer>,
    injector: Arc<Injector>,
    context_module: Arc<Module>,
    is_initialized: bool,
}

impl VantaApplicationContext {
    pub fn new(
        container: Arc<VantaContainer>,
        injector: Arc<Injector>,
        context_module: Arc<Module>,
    ) -> Self {
        Self {
            container,
            injector,
            context_module,
            is_initialized: false,
        }
    }

    pub fn container(&self) -> &Arc<VantaContainer> {
        &self.container
    }

    pub fn injector(&self) -> &Arc<Injector> {
        &self.injector
    }

    /// Selects a specific module context to resolve providers from (`app.select::<Module>()`).
    pub fn select<M: 'static>(&self) -> Result<Self, CoreError> {
        self.select_by_token(&ModuleToken::of::<M>(), std::any::type_name::<M>())
    }

    pub fn select_by_token(&self, token: &ModuleToken, name: &str) -> Result<Self, CoreError> {
        let selected = self
            .container
            .get_module(token)
            .ok_or_else(|| CoreError::UnknownModule(name.to_string()))?;

        Ok(Self {
            container: self.container.clone(),
            injector: self.injector.clone(),
            context_module: selected,
            is_initialized: self.is_initialized,
        })
    }

    /// Retrieves a singleton provider or controller within the active module context.
    pub async fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, CoreError> {
        let module_ref = ModuleRef::new(
            self.container.clone(),
            self.context_module.clone(),
            self.injector.clone(),
        );
        module_ref.get::<T>().await
    }

    /// Resolves a singleton, request-scoped, or transient provider for `context_id`.
    pub async fn resolve<T: Send + Sync + 'static>(
        &self,
        context_id: ContextId,
    ) -> Result<Arc<T>, CoreError> {
        let module_ref = ModuleRef::new(
            self.container.clone(),
            self.context_module.clone(),
            self.injector.clone(),
        );
        module_ref.resolve::<T>(context_id).await
    }

    /// Runs `OnModuleInit` and `OnApplicationBootstrap` hooks in descending topological distance order.
    pub async fn init(&mut self) -> Result<(), CoreError> {
        if self.is_initialized {
            return Ok(());
        }

        let modules = self.modules_by_distance_desc();
        for module in &modules {
            for wrapper in module.all_wrappers() {
                wrapper.run_on_module_init().await?;
            }
        }
        for module in &modules {
            for wrapper in module.all_wrappers() {
                wrapper.run_on_app_bootstrap().await?;
            }
        }

        self.is_initialized = true;
        Ok(())
    }

    /// Runs `OnModuleDestroy`, `BeforeApplicationShutdown`, and `OnApplicationShutdown` in reverse order.
    pub async fn close(&self, signal: Option<&str>) -> Result<(), CoreError> {
        let mut modules = self.modules_by_distance_desc();
        modules.reverse();

        for module in &modules {
            for wrapper in module.all_wrappers() {
                wrapper.run_on_module_destroy().await?;
            }
        }
        for module in &modules {
            for wrapper in module.all_wrappers() {
                wrapper.run_before_app_shutdown(signal).await?;
            }
        }
        for module in &modules {
            for wrapper in module.all_wrappers() {
                wrapper.run_on_app_shutdown(signal).await?;
            }
        }
        Ok(())
    }

    fn modules_by_distance_desc(&self) -> Vec<Arc<Module>> {
        let mut modules = self.container.get_modules_ordered();
        modules.sort_by_key(|m| Reverse(m.distance()));
        modules
    }
}
