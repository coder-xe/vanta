use axum::http::StatusCode;
use serde_json::json;
use std::sync::{Arc, Mutex};
use vanta::prelude::*;

#[tokio::test]
async fn test_lifecycle_hooks_distance_order() {
    let events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    struct HookNode {
        label: &'static str,
        events: Arc<Mutex<Vec<String>>>,
    }

    impl OnModuleInit for HookNode {
        fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("init:{}", self.label));
                Ok(())
            })
        }
    }

    impl OnApplicationBootstrap for HookNode {
        fn on_application_bootstrap(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("bootstrap:{}", self.label));
                Ok(())
            })
        }
    }

    impl OnModuleDestroy for HookNode {
        fn on_module_destroy(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("destroy:{}", self.label));
                Ok(())
            })
        }
    }

    impl BeforeApplicationShutdown for HookNode {
        fn before_application_shutdown(
            &self,
            sig: Option<&str>,
        ) -> BoxFuture<'_, Result<(), CoreError>> {
            let s = sig.unwrap_or("").to_string();
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("before_shutdown:{}:{s}", self.label));
                Ok(())
            })
        }
    }

    impl OnApplicationShutdown for HookNode {
        fn on_application_shutdown(
            &self,
            sig: Option<&str>,
        ) -> BoxFuture<'_, Result<(), CoreError>> {
            let s = sig.unwrap_or("").to_string();
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("shutdown:{}:{s}", self.label));
                Ok(())
            })
        }
    }

    fn hooks() -> LifecycleCallbacks {
        LifecycleCallbacks::default()
            .with_on_module_init::<HookNode>()
            .with_on_app_bootstrap::<HookNode>()
            .with_on_module_destroy::<HookNode>()
            .with_before_app_shutdown::<HookNode>()
            .with_on_app_shutdown::<HookNode>()
    }

    struct LeafTag;
    struct RootTag;

    struct LeafHook(HookNode);
    impl OnModuleInit for LeafHook {
        fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            self.0.on_module_init()
        }
    }
    impl OnApplicationBootstrap for LeafHook {
        fn on_application_bootstrap(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            self.0.on_application_bootstrap()
        }
    }
    impl OnModuleDestroy for LeafHook {
        fn on_module_destroy(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            self.0.on_module_destroy()
        }
    }
    impl BeforeApplicationShutdown for LeafHook {
        fn before_application_shutdown(
            &self,
            s: Option<&str>,
        ) -> BoxFuture<'_, Result<(), CoreError>> {
            self.0.before_application_shutdown(s)
        }
    }
    impl OnApplicationShutdown for LeafHook {
        fn on_application_shutdown(&self, s: Option<&str>) -> BoxFuture<'_, Result<(), CoreError>> {
            self.0.on_application_shutdown(s)
        }
    }

    let leaf_hooks = LifecycleCallbacks::default()
        .with_on_module_init::<LeafHook>()
        .with_on_app_bootstrap::<LeafHook>()
        .with_on_module_destroy::<LeafHook>()
        .with_before_app_shutdown::<LeafHook>()
        .with_on_app_shutdown::<LeafHook>();

    let ev_leaf = events.clone();
    let ev_root = events.clone();

    let leaf_mod = ModuleBuilder::for_module::<LeafTag>()
        .provider_with_hooks::<LeafHook, _, _>(
            Scope::Default,
            move |_, _| {
                let ev = ev_leaf.clone();
                async move {
                    Ok(LeafHook(HookNode {
                        label: "leaf",
                        events: ev,
                    }))
                }
            },
            leaf_hooks,
        )
        .build();

    let root_mod = ModuleBuilder::for_module::<RootTag>()
        .import_definition(leaf_mod)
        .provider_with_hooks::<HookNode, _, _>(
            Scope::Default,
            move |_, _| {
                let ev = ev_root.clone();
                async move {
                    Ok(HookNode {
                        label: "root",
                        events: ev,
                    })
                }
            },
            hooks(),
        )
        .build();

    let ctx = VantaFactory::create_application_context_from_definition(root_mod)
        .await
        .unwrap();
    ctx.close(Some("SIGTERM")).await.unwrap();

    assert_eq!(
        *events.lock().unwrap(),
        vec![
            "init:leaf",
            "init:root",
            "bootstrap:leaf",
            "bootstrap:root",
            "destroy:root",
            "destroy:leaf",
            "before_shutdown:root:SIGTERM",
            "before_shutdown:leaf:SIGTERM",
            "shutdown:root:SIGTERM",
            "shutdown:leaf:SIGTERM",
        ]
    );
}

#[tokio::test]
async fn test_repl_and_microservice_send_and_emit() {
    #[derive(Injectable)]
    struct NodeA {
        #[inject("A".to_string())]
        name: String,
    }

    #[module(providers = [NodeA])]
    struct MsMod;

    let ctx = VantaFactory::create_application_context::<MsMod>()
        .await
        .unwrap();
    assert!(Repl::eval(&ctx, "modules").contains("MsMod"));
    assert!(Repl::eval(&ctx, "providers").contains("NodeA"));
    assert!(Repl::eval(&ctx, "help").contains("routes"));

    let mut ms = VantaFactory::create_microservice::<MsMod>().await.unwrap();
    ms.use_global_pipe(ValidationPipe::new().require(["x"]));
    ms.message_pattern("double", |payload, _ctx_id, mref| async move {
        let node = mref.get::<NodeA>().await?;
        let x = payload["x"].as_i64().unwrap_or(0);
        Ok(json!({ "from": node.name, "val": x * 2 }))
    });
    ms.init().await.unwrap();

    let ms_ok = ms.send("double", json!({ "x": 21 })).await.unwrap();
    assert_eq!(ms_ok, json!({ "from": "A", "val": 42 }));
    let ms_err = ms.send("double", json!({})).await.unwrap_err();
    assert_eq!(ms_err.status, StatusCode::BAD_REQUEST);
    ms.emit("double", json!({ "x": 1 })).await.unwrap();
}
