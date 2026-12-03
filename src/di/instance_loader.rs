use crate::{
    di::{container::VantaContainer, injectable::Injector},
    error::CoreError,
};
use std::sync::Arc;

/// Instantiates all static (singleton) providers and controllers registered in `VantaContainer`.
pub struct InstanceLoader {
    container: Arc<VantaContainer>,
    injector: Arc<Injector>,
}

impl InstanceLoader {
    pub fn new(container: Arc<VantaContainer>, injector: Arc<Injector>) -> Self {
        Self {
            container,
            injector,
        }
    }

    pub async fn create_instances_of_dependencies(&self) -> Result<(), CoreError> {
        for module in self.container.get_modules_ordered() {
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
        }
        Ok(())
    }
}
