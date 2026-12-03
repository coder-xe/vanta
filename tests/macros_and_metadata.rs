use axum::{
    Json,
    body::{Body as AxumBody, to_bytes},
    extract::Request,
    http::{HeaderValue, StatusCode},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;
use vanta::prelude::*;

async fn read_json(res: Response) -> (StatusCode, Value) {
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn test_macros_and_di_middleware_ergonomics() {
    #[derive(Injectable)]
    struct GreetingSvc {
        #[inject("hello from macro DI".to_string())]
        msg: String,
    }

    #[derive(Injectable)]
    struct HeaderMw {
        svc: Arc<GreetingSvc>,
    }

    impl VantaMiddleware for HeaderMw {
        fn use_middleware(&self, req: Request, next: MiddlewareNext) -> BoxFuture<'_, Response> {
            let msg = self.svc.msg.clone();
            Box::pin(async move {
                let mut res = next.run(req).await;
                res.headers_mut()
                    .insert("x-di-mw", HeaderValue::from_str(&msg).unwrap());
                res
            })
        }
    }

    #[derive(Injectable)]
    struct MacroCtrl {
        svc: Arc<GreetingSvc>,
    }

    #[controller("/macro")]
    impl MacroCtrl {
        #[get("/:name")]
        async fn greet(&self, #[param] name: String) -> Json<Value> {
            Json(json!({
                "greeting": format!("{}, {name}", self.svc.msg),
            }))
        }
    }

    #[module(
        providers = [GreetingSvc],
        controllers = [MacroCtrl],
        configure,
    )]
    struct MacroMod;

    impl MacroMod {
        fn configure(consumer: &mut MiddlewareConsumer) {
            consumer
                .apply_provider::<HeaderMw>()
                .for_controller::<MacroCtrl>();
        }
    }

    let mut app = VantaFactory::create::<MacroMod>().await.unwrap();
    let router = app.into_router().await.unwrap();

    let res = router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/macro/rust")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.headers().get("x-di-mw").unwrap(), "hello from macro DI");
    let (status, json) = read_json(res).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["greeting"], "hello from macro DI, rust");
}

#[tokio::test]
async fn test_reflector_versioning_cors_typed_extractors_and_inspector() {
    #[derive(Injectable)]
    struct RolePolicyGuard {
        _reflector: Arc<Reflector>,
    }

    impl CanActivate for RolePolicyGuard {
        fn can_activate<'a>(
            &'a self,
            ctx: &'a mut ExecutionContext,
        ) -> BoxFuture<'a, Result<bool, HttpException>> {
            Box::pin(async move {
                let merged_tags = Reflector::get_all_and_merge::<String>("tags", ctx);
                assert!(merged_tags.contains(&"ctrl-tag".to_string()));
                let Some(roles) = Reflector::get_all_and_override::<Vec<String>>("roles", ctx)
                else {
                    return Ok(true);
                };
                let got = ctx
                    .headers
                    .get("x-role")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                Ok(roles.iter().any(|r| r == got))
            })
        }
    }

    #[derive(Injectable)]
    struct CounterSvc {
        #[inject(7)]
        factor: u64,
    }

    #[derive(Injectable)]
    struct VersionedCtrl;

    #[controller("/orders")]
    #[version("1")]
    #[meta("tags", ["ctrl-tag"])]
    #[use_guard_providers(RolePolicyGuard)]
    impl VersionedCtrl {
        #[get("/:id")]
        #[roles("admin")]
        #[meta("tags", ["route-tag"])]
        async fn get_v1(&self, #[param("id")] id: u64) -> Json<Value> {
            Json(json!({ "version": "1", "id": id }))
        }

        #[get("/:id")]
        #[version("2")]
        async fn get_v2(&self, #[param("id")] id: u64) -> Json<Value> {
            Json(json!({ "version": "2", "id": id }))
        }
    }

    #[derive(Deserialize)]
    struct QueryFilter {
        q: String,
    }

    #[derive(Deserialize)]
    struct EchoDto {
        name: String,
    }

    struct TypedCtrl;
    impl Controller for TypedCtrl {
        fn prefix() -> &'static str {
            "/typed"
        }

        fn routes(self: Arc<Self>) -> Vec<RouteDefinition> {
            vec![RouteDefinition::typed(
                RouteMethod::Post,
                "/:id",
                "echoTyped",
                |(Param(id), Query(qf), ReqInject(svc), Body(dto)): (
                    Param<u64>,
                    Query<QueryFilter>,
                    ReqInject<CounterSvc>,
                    Body<EchoDto>,
                )| async move {
                    Json(json!({
                        "score": id * svc.factor,
                        "q": qf.q,
                        "name": dto.name,
                    }))
                },
            )]
        }
    }

    let module_def = ModuleBuilder::for_module::<VersionedCtrl>()
        .provider::<CounterSvc>()
        .controller::<VersionedCtrl>()
        .controller_factory::<TypedCtrl, _, _>(|_| async { Ok(TypedCtrl) })
        .build();

    let mut app = VantaFactory::create_from_definition(module_def)
        .await
        .unwrap();
    app.set_global_prefix("api");
    app.enable_versioning(VersioningType::uri());
    app.enable_cors_default();

    let router = app.into_router().await.unwrap();

    let preflight = router
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/v1/orders/10")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        preflight
            .headers()
            .get("access-control-allow-origin")
            .unwrap(),
        "*"
    );

    let denied = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders/10")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);

    let v1_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/orders/10")
                .header("x-role", "admin")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (s1, j1) = read_json(v1_ok).await;
    assert_eq!(s1, StatusCode::OK);
    assert_eq!(j1, json!({ "version": "1", "id": 10 }));

    let v2_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v2/orders/99")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (s2, j2) = read_json(v2_ok).await;
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(j2, json!({ "version": "2", "id": 99 }));

    let typed_res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/typed/6?q=rust")
                .header("content-type", "application/json")
                .body(AxumBody::from(r#"{"name":"typed"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let (st, jt) = read_json(typed_res).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(jt, json!({ "score": 42, "q": "rust", "name": "typed" }));

    let discovery = app.get::<DiscoveryService>().await.unwrap();
    assert!(discovery.get_controllers().len() >= 2);
    let graph = app.inspect_graph();
    assert!(graph.routes.iter().any(|r| r.path == "/api/v1/orders/{id}"));
    assert!(graph.routes.iter().any(|r| r.path == "/api/v2/orders/{id}"));
}
