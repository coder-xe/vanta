use axum::{
    Json,
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tower::ServiceExt;
use vanta::prelude::*;

async fn read_json(res: Response) -> (StatusCode, Value) {
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn test_request_pipeline_scopes_and_enhancer_order() {
    let trace_log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let req_counter = Arc::new(AtomicUsize::new(0));
    let trans_counter = Arc::new(AtomicUsize::new(0));

    struct ReqScoped(usize);
    struct TransScoped(usize);

    struct TraceMiddleware(Arc<Mutex<Vec<String>>>);
    impl VantaMiddleware for TraceMiddleware {
        fn use_middleware(&self, req: Request, next: MiddlewareNext) -> BoxFuture<'_, Response> {
            let log = self.0.clone();
            Box::pin(async move {
                log.lock().unwrap().push("middleware:before".to_string());
                let res = next.run(req).await;
                log.lock().unwrap().push("middleware:after".to_string());
                res
            })
        }
    }

    struct TraceGuard(&'static str, Arc<Mutex<Vec<String>>>, bool);
    impl CanActivate for TraceGuard {
        fn can_activate<'a>(
            &'a self,
            ctx: &'a mut ExecutionContext,
        ) -> BoxFuture<'a, Result<bool, HttpException>> {
            Box::pin(async move {
                self.1.lock().unwrap().push(format!("guard:{}", self.0));
                if ctx.headers.get("x-deny").is_some() {
                    return Ok(false);
                }
                ctx.insert_extension("guard-passed".to_string());
                Ok(self.2)
            })
        }
    }

    struct TraceInterceptor(&'static str, Arc<Mutex<Vec<String>>>);
    impl VantaInterceptor for TraceInterceptor {
        fn intercept<'a>(
            &'a self,
            _ctx: &'a ExecutionContext,
            req: Request,
            next: CallHandler<'a>,
        ) -> BoxFuture<'a, Result<Response, HttpException>> {
            Box::pin(async move {
                self.1
                    .lock()
                    .unwrap()
                    .push(format!("interceptor:{}:before", self.0));
                let mut res = next.handle(req).await?;
                self.1
                    .lock()
                    .unwrap()
                    .push(format!("interceptor:{}:after", self.0));
                res.headers_mut().insert(
                    axum::http::header::HeaderName::from_static("x-intercepted"),
                    HeaderValue::from_static("yes"),
                );
                Ok(res)
            })
        }
    }

    struct UpperPipe(Arc<Mutex<Vec<String>>>);
    impl PipeTransform for UpperPipe {
        fn transform<'a>(
            &'a self,
            mut value: Value,
            metadata: &'a ArgumentMetadata,
        ) -> BoxFuture<'a, Result<Value, HttpException>> {
            Box::pin(async move {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("pipe:{:?}", metadata.param_type));
                if let Some(s) = value.get("name").and_then(Value::as_str) {
                    value["name"] = Value::String(s.to_uppercase());
                }
                Ok(value)
            })
        }
    }

    struct SpecificFilter(&'static str);
    impl ExceptionFilter for SpecificFilter {
        fn catch<'a>(
            &'a self,
            exception: &'a HttpException,
            _ctx: &'a ExecutionContext,
        ) -> BoxFuture<'a, Option<Response>> {
            Box::pin(async move {
                Some(
                    (
                        exception.status,
                        Json(json!({
                            "caughtBy": self.0,
                            "message": exception.message,
                        })),
                    )
                        .into_response(),
                )
            })
        }
    }

    struct ItemsController {
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Controller for ItemsController {
        fn prefix() -> &'static str {
            "/items"
        }

        fn routes(self: Arc<Self>) -> Vec<RouteDefinition> {
            let log1 = self.log.clone();
            let log2 = self.log.clone();
            vec![
                RouteDefinition::new(
                    RouteMethod::Post,
                    "/:id",
                    "createItem",
                    move |ctx: RouteContext| {
                        let log = log1.clone();
                        async move {
                            let id: u64 = ctx.param_as("id")?;
                            let r1 = ctx.resolve::<ReqScoped>().await?;
                            let r2 = ctx.resolve::<ReqScoped>().await?;
                            assert_eq!(r1.0, r2.0);

                            let t1 = ctx.resolve::<TransScoped>().await?;
                            let t2 = ctx.resolve::<TransScoped>().await?;
                            assert_ne!(t1.0, t2.0);

                            let guard_ext = ctx.extension::<String>().cloned().unwrap_or_default();
                            let body: Value = ctx.json().await?;
                            log.lock().unwrap().push("handler".to_string());

                            Ok(Json(json!({
                                "id": id,
                                "reqId": r1.0,
                                "transIds": [t1.0, t2.0],
                                "guardExt": guard_ext,
                                "body": body,
                            }))
                            .into_response())
                        }
                    },
                )
                .use_pipe(ParseIntPipe)
                .use_pipe(UpperPipe(log2)),
                RouteDefinition::new(RouteMethod::Get, "/fail", "failRoute", |_| async {
                    Err(HttpException::bad_request("boom"))
                })
                .use_filter(SpecificFilter("route-filter")),
            ]
        }
    }

    let log_for_mod = trace_log.clone();
    let req_c = req_counter.clone();
    let trans_c = trans_counter.clone();

    let module_def = ModuleBuilder::for_module::<ItemsController>()
        .request_scoped::<ReqScoped, _, _>(move |_, _| {
            let c = req_c.clone();
            async move { Ok(ReqScoped(c.fetch_add(1, Ordering::SeqCst) + 1)) }
        })
        .transient::<TransScoped, _, _>(move |_, _| {
            let c = trans_c.clone();
            async move { Ok(TransScoped(c.fetch_add(1, Ordering::SeqCst) + 1)) }
        })
        .controller_factory::<ItemsController, _, _>(move |_| {
            let l = log_for_mod.clone();
            async move { Ok(ItemsController { log: l }) }
        })
        .configure_middleware(|consumer| {
            consumer
                .apply_one(Arc::new(TraceMiddleware(trace_log.clone())))
                .exclude(["/items/fail"])
                .for_routes(["/items"]);
        })
        .build();

    let mut app = VantaFactory::create_from_definition(module_def)
        .await
        .unwrap();
    app.set_global_prefix_with_excludes("api", vec!["/items/fail".to_string()]);
    app.use_global_guard(TraceGuard("global", trace_log.clone(), true));
    app.use_global_interceptor(TraceInterceptor("global", trace_log.clone()));
    app.use_global_filter(SpecificFilter("global-filter"));

    let router = app.into_router().await.unwrap();

    let req = Request::builder()
        .method("POST")
        .uri("/api/items/42")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"name":"vanta"}"#))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.headers().get("x-intercepted").unwrap(), "yes");
    let (status, json) = read_json(res).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["id"], 42);
    assert_eq!(json["reqId"], 1);
    assert_eq!(json["transIds"], json!([1, 2]));
    assert_eq!(json["guardExt"], "guard-passed");
    assert_eq!(json["body"]["name"], "VANTA");

    assert_eq!(
        *trace_log.lock().unwrap(),
        vec![
            "middleware:before",
            "guard:global",
            "interceptor:global:before",
            "pipe:Param",
            "pipe:Body",
            "handler",
            "interceptor:global:after",
            "middleware:after",
        ]
    );

    let req2 = Request::builder()
        .method("POST")
        .uri("/api/items/7")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"name":"rust"}"#))
        .unwrap();
    let (_, json2) = read_json(router.clone().oneshot(req2).await.unwrap()).await;
    assert_eq!(json2["reqId"], 2);

    let denied_req = Request::builder()
        .method("POST")
        .uri("/api/items/7")
        .header("x-deny", "1")
        .body(Body::empty())
        .unwrap();
    let (denied_status, denied_json) =
        read_json(router.clone().oneshot(denied_req).await.unwrap()).await;
    assert_eq!(denied_status, StatusCode::FORBIDDEN);
    assert_eq!(denied_json["caughtBy"], "global-filter");

    let fail_req = Request::builder()
        .method("GET")
        .uri("/items/fail")
        .body(Body::empty())
        .unwrap();
    let (fail_status, fail_json) = read_json(router.oneshot(fail_req).await.unwrap()).await;
    assert_eq!(fail_status, StatusCode::BAD_REQUEST);
    assert_eq!(fail_json["caughtBy"], "route-filter");
    assert_eq!(fail_json["message"], "boom");

    let mw_count = trace_log
        .lock()
        .unwrap()
        .iter()
        .filter(|e| *e == "middleware:before")
        .count();
    assert_eq!(mw_count, 3);
}

#[tokio::test]
async fn test_base_exception_filter_and_select_module() {
    struct AlphaSvc(&'static str);
    struct AlphaMod;
    impl VantaModule for AlphaMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .value_provider(AlphaSvc("alpha"))
                .build()
        }
    }

    struct ErrCtrl;
    impl Controller for ErrCtrl {
        fn prefix() -> &'static str {
            "/check"
        }

        fn routes(self: Arc<Self>) -> Vec<RouteDefinition> {
            vec![
                RouteDefinition::new(RouteMethod::Get, "/:id", "check", |ctx| async move {
                    let id = ctx.param_as::<u64>("id")?;
                    Ok(Json(json!({ "id": id })).into_response())
                })
                .use_pipe(ParseIntPipe),
            ]
        }
    }

    struct RootMod;
    impl VantaModule for RootMod {
        fn register() -> ModuleDefinition {
            ModuleBuilder::for_module::<Self>()
                .import::<AlphaMod>()
                .controller_factory::<ErrCtrl, _, _>(|_| async { Ok(ErrCtrl) })
                .build()
        }
    }

    let mut app = VantaFactory::create::<RootMod>().await.unwrap();

    let alpha_ctx = app.select::<AlphaMod>().unwrap();
    assert_eq!(alpha_ctx.get::<AlphaSvc>().await.unwrap().0, "alpha");

    assert!(matches!(
        app.get::<AlphaSvc>().await,
        Err(CoreError::UnknownDependencies { .. })
    ));

    let router = app.into_router().await.unwrap();
    let res = router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/check/not-a-number")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = read_json(res).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["statusCode"], 400);
    assert_eq!(body["error"], "Bad Request");
    assert_eq!(
        body["message"],
        "Validation failed (numeric string is expected)"
    );
}

#[tokio::test]
async fn test_header_media_versioning_validation_pipe_and_sse() {
    struct GlobalTagMiddleware;
    impl VantaMiddleware for GlobalTagMiddleware {
        fn use_middleware(&self, req: Request, next: MiddlewareNext) -> BoxFuture<'_, Response> {
            Box::pin(async move {
                let mut res = next.run(req).await;
                res.headers_mut()
                    .insert("x-global-mw", HeaderValue::from_static("applied"));
                res
            })
        }
    }

    #[derive(Injectable)]
    struct NotesCtrl;

    #[controller("/notes")]
    impl NotesCtrl {
        #[get("/")]
        #[version("1")]
        async fn list_v1(&self) -> Json<Value> {
            Json(json!({ "ver": "1" }))
        }

        #[get("/")]
        #[version("2")]
        async fn list_v2(&self) -> Json<Value> {
            Json(json!({ "ver": "2" }))
        }

        #[post("/")]
        #[version("1")]
        #[use_pipes(ValidationPipe::new().require(["title"]).whitelist(["title"]).forbid_non_whitelisted())]
        async fn create(&self, #[body] dto: Value) -> Json<Value> {
            Json(dto)
        }

        #[get("/stream")]
        #[version("1")]
        async fn stream(&self) -> Response {
            sse_events([(Some("ping".to_string()), json!({ "n": 1 }))])
        }
    }

    #[module(controllers = [NotesCtrl])]
    struct NotesMod;

    let mut app = VantaFactory::create::<NotesMod>().await.unwrap();
    app.enable_versioning(VersioningType::header("x-api-version"));
    app.use_middleware(GlobalTagMiddleware);
    let router = app.into_router().await.unwrap();

    let r1 = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/notes")
                .header("x-api-version", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.headers().get("x-global-mw").unwrap(), "applied");
    assert_eq!(read_json(r1).await.1, json!({ "ver": "1" }));

    let r2 = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/notes")
                .header("x-api-version", "2")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(r2).await.1, json!({ "ver": "2" }));

    let r404 = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/notes")
                .header("x-api-version", "99")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r404.status(), StatusCode::NOT_FOUND);

    let invalid = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes")
                .header("x-api-version", "1")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"title":"hi","extra":123}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let sse_res = router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/notes/stream")
                .header("x-api-version", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.status(), StatusCode::OK);
    let ct = sse_res
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(ct.contains("text/event-stream"));
    let sse_bytes = to_bytes(sse_res.into_body(), usize::MAX).await.unwrap();
    let sse_text = String::from_utf8(sse_bytes.to_vec()).unwrap();
    assert!(sse_text.contains("event: ping"));
    assert!(sse_text.contains(r#"{"n":1}"#));

    let mut media_app = VantaFactory::create::<NotesMod>().await.unwrap();
    media_app.enable_versioning(VersioningType::media_type("v"));
    let media_router = media_app.into_router().await.unwrap();
    let media_res = media_router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/notes")
                .header("accept", "application/json;v=2")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(media_res).await.1, json!({ "ver": "2" }));
}
