use std::sync::{Arc, Mutex};
use vanta::core::{
    BoxFuture, CoreError, Lazy, LazyModuleLoader, ModuleBuilder, ModuleDefinition, OnModuleInit,
    VantaFactory, VantaModule,
};

struct SecretService;
struct PublicService(&'static str);
struct ConsumerService(Arc<PublicService>);
struct BrokenConsumer;

#[tokio::test]
async fn test_module_encapsulation_blocks_unexported_providers() {
    struct PrivateModule;
    impl VantaModule for PrivateModule {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .value_provider(SecretService)
                .build()
        }
    }

    struct RootModule;
    impl VantaModule for RootModule {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .import::<PrivateModule>()
                .singleton::<BrokenConsumer, _, _>(|m| async move {
                    let _ = m.get::<SecretService>().await?;
                    Ok(BrokenConsumer)
                })
                .build()
        }
    }

    let err = match VantaFactory::create_application_context::<RootModule>().await {
        Ok(_) => panic!("Expected UnknownDependencies error for unexported SecretService"),
        Err(e) => e,
    };
    assert!(matches!(err, CoreError::UnknownDependencies { .. }));
}

#[tokio::test]
async fn test_module_exports_and_reexports_and_global_scope() {
    struct GlobalConfig(&'static str);
    struct GlobalMod;
    impl VantaModule for GlobalMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .global()
                .value_provider(GlobalConfig("prod"))
                .export::<GlobalConfig>()
                .build()
        }
    }

    struct LeafMod;
    impl VantaModule for LeafMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .value_provider(PublicService("from-leaf"))
                .export::<PublicService>()
                .build()
        }
    }

    struct MiddleMod;
    impl VantaModule for MiddleMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .import::<LeafMod>()
                .export_module::<LeafMod>()
                .build()
        }
    }

    struct AppMod;
    impl VantaModule for AppMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .import::<GlobalMod>()
                .import::<MiddleMod>()
                .singleton::<ConsumerService, _, _>(|m| async move {
                    let pub_svc = m.get::<PublicService>().await?;
                    let cfg = m.get::<GlobalConfig>().await?;
                    assert_eq!(cfg.0, "prod");
                    Ok(ConsumerService(pub_svc))
                })
                .build()
        }
    }

    let ctx = VantaFactory::create_application_context::<AppMod>()
        .await
        .expect("Should resolve re-exported and global providers");
    let consumer = ctx.get::<ConsumerService>().await.unwrap();
    assert_eq!(consumer.0.0, "from-leaf");
}

#[tokio::test]
async fn test_circular_provider_dependency_is_detected() {
    struct ServiceA;
    struct ServiceB;

    struct CycleMod;
    impl VantaModule for CycleMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .singleton::<ServiceA, _, _>(|m| async move {
                    let _ = m.get::<ServiceB>().await?;
                    Ok(ServiceA)
                })
                .singleton::<ServiceB, _, _>(|m| async move {
                    let _ = m.get::<ServiceA>().await?;
                    Ok(ServiceB)
                })
                .build()
        }
    }

    let err = match VantaFactory::create_application_context::<CycleMod>().await {
        Ok(_) => panic!("Expected CircularDependency error"),
        Err(e) => e,
    };
    assert!(matches!(err, CoreError::CircularDependency { .. }));
}

#[tokio::test]
async fn test_lazy_ref_and_lazy_module_loader() {
    use vanta::prelude::{Injectable, module};

    #[derive(Injectable)]
    struct NodeA {
        #[inject("A".to_string())]
        name: String,
        b: Lazy<NodeB>,
    }

    #[derive(Injectable)]
    struct NodeB {
        #[inject("B".to_string())]
        name: String,
        a: Arc<NodeA>,
    }

    #[module(providers = [NodeA, NodeB])]
    struct LazyRefMod;

    #[derive(Injectable)]
    #[hooks(on_module_init)]
    struct LazyFeatureSvc {
        #[inject(Mutex::new(false))]
        initialized: Mutex<bool>,
    }

    impl OnModuleInit for LazyFeatureSvc {
        fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async move {
                *self.initialized.lock().unwrap() = true;
                Ok(())
            })
        }
    }

    #[module(providers = [LazyFeatureSvc], exports = [LazyFeatureSvc])]
    struct LazyFeatureMod;

    let ctx = VantaFactory::create_application_context::<LazyRefMod>()
        .await
        .unwrap();
    let node_a = ctx.get::<NodeA>().await.unwrap();
    let node_b = node_a.b.get().await.unwrap();
    assert_eq!(node_b.name, "B");
    assert_eq!(node_b.a.name, "A");

    let lazy_loader = ctx.get::<LazyModuleLoader>().await.unwrap();
    let lazy_mod_ref = lazy_loader.load::<LazyFeatureMod>().await.unwrap();
    let feature_svc = lazy_mod_ref.get::<LazyFeatureSvc>().await.unwrap();
    assert!(*feature_svc.initialized.lock().unwrap());
}
