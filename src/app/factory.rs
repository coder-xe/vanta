use crate::{
    app::{
        application::VantaApplication, config::ApplicationConfig, context::VantaApplicationContext,
    },
    di::{Injector, InstanceLoader, VantaContainer},
    error::CoreError,
    microservice::VantaMicroservice,
    module::{DependenciesScanner, ModuleDefinition, VantaModule},
};
use std::sync::Arc;

/// Vanta factory entry point for bootstrapping HTTP apps, microservices, and DI contexts.
pub struct VantaFactory;

impl VantaFactory {
    /// Creates an HTTP `VantaApplication` from a root `VantaModule`.
    pub async fn create<M: VantaModule>() -> Result<VantaApplication, CoreError> {
        Self::create_from_definition(M::register()).await
    }

    /// Creates an HTTP `VantaApplication` from an explicit `ModuleDefinition`.
    pub async fn create_from_definition(
        root_module: ModuleDefinition,
    ) -> Result<VantaApplication, CoreError> {
        let ctx = Self::bootstrap(root_module).await?;
        Ok(VantaApplication::new(ctx))
    }

    /// Creates a `VantaMicroservice` from a root `VantaModule`.
    pub async fn create_microservice<M: VantaModule>() -> Result<VantaMicroservice, CoreError> {
        Self::create_microservice_from_definition(M::register()).await
    }

    /// Creates a `VantaMicroservice` from an explicit `ModuleDefinition`.
    pub async fn create_microservice_from_definition(
        root_module: ModuleDefinition,
    ) -> Result<VantaMicroservice, CoreError> {
        let ctx = Self::bootstrap(root_module).await?;
        Ok(VantaMicroservice::new(ctx))
    }

    /// Creates and initializes a standalone DI `VantaApplicationContext` without an HTTP server.
    pub async fn create_application_context<M: VantaModule>()
    -> Result<VantaApplicationContext, CoreError> {
        Self::create_application_context_from_definition(M::register()).await
    }

    pub async fn create_application_context_from_definition(
        root_module: ModuleDefinition,
    ) -> Result<VantaApplicationContext, CoreError> {
        let mut ctx = Self::bootstrap(root_module).await?;
        ctx.init().await?;
        Ok(ctx)
    }

    async fn bootstrap(
        root_module: ModuleDefinition,
    ) -> Result<VantaApplicationContext, CoreError> {
        let app_config = Arc::new(ApplicationConfig::new());
        let container = Arc::new(VantaContainer::new(app_config));
        let injector = Arc::new(Injector::new());

        let scanner = DependenciesScanner::with_injector(container.clone(), injector.clone());
        let root_token = scanner.scan(root_module)?;

        let loader = InstanceLoader::new(container.clone(), injector.clone());
        loader.create_instances_of_dependencies().await?;

        let root_module_ref = container
            .get_module(&root_token)
            .ok_or_else(|| CoreError::UnknownModule("RootModule".to_string()))?;

        Ok(VantaApplicationContext::new(
            container,
            injector,
            root_module_ref,
        ))
    }
}
