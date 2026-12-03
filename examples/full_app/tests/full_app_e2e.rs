use axum::{
    body::{Body as AxumBody, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use full_app::build_app;
use full_app::config::AppSettings;
use full_app::jobs::JobsCoordinator;
use vanta::opentelemetry::TelemetryService;
use vanta::prelude::*;
use vanta::queue::QueueService;
use vanta::static_files::StaticFilesService;
use vanta::tooling::DiscoveryService;
use vanta::ws::WsGateway;

async fn read_json(res: axum::response::Response) -> (StatusCode, Value) {
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn full_app_exercises_all_vanta_features() {
    let mut app = build_app().await.expect("full_app should bootstrap");

    // 1. Config, Telemetry, StaticFiles, Discovery, and Repl
    let settings = app.context().get::<AppSettings>().await.unwrap();
    let cfg = settings.load().unwrap();
    assert_eq!(cfg.name, "vanta-full-example");

    let telemetry = app.context().get::<TelemetryService>().await.unwrap();
    assert_eq!(telemetry.config().service_name, "vanta-app");

    let static_files = app.context().get::<StaticFilesService>().await.unwrap();
    assert!(static_files.resolve_path("../secret").is_none());

    let discovery = app.context().get::<DiscoveryService>().await.unwrap();
    assert!(!discovery.get_modules().is_empty());

    let repl_out = Repl::eval(app.context(), "modules");
    assert!(repl_out.contains("CatsModule"));

    // Subscribe to WebSocket room before hitting HTTP endpoints
    let ws = app.context().get::<WsGateway>().await.unwrap();
    let mut ws_rx = ws.join("cats").await;

    let queue = app.context().get::<QueueService>().await.unwrap();
    let jobs = app.context().get::<JobsCoordinator>().await.unwrap();

    let router = app.into_router().await.unwrap();

    // 2. Dynamic OpenAPI (/api-json and /api)
    let (spec_status, spec_json) = read_json(
        router
            .clone()
            .oneshot(Request::builder().uri("/api-json").body(AxumBody::empty()).unwrap())
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(spec_status, StatusCode::OK);
    assert!(spec_json["paths"].get("/cats").is_some());
    assert!(spec_json["paths"].get("/health").is_some());

    let ui_res = router
        .clone()
        .oneshot(Request::builder().uri("/api").body(AxumBody::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(ui_res.status(), StatusCode::OK);

    // 3. Health endpoint
    let (health_status, health_json) = read_json(
        router
            .clone()
            .oneshot(Request::builder().uri("/health").body(AxumBody::empty()).unwrap())
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(health_status, StatusCode::OK);
    assert_eq!(health_json["status"], "up");

    // 4. ValidationPipe + #[derive(Validate)] rejects bad input
    let (bad_status, bad_json) = read_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/cats")
                    .header("content-type", "application/json")
                    .body(AxumBody::from(
                        json!({
                            "name": "A",
                            "age": -1,
                            "breed": "",
                            "extraField": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(bad_status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_json["path"], "/cats");

    // 5. Create valid cat (triggers SeaORM repo, Redis cache, EventBus, QueueService, WsGateway, Interceptors, Middleware)
    let create_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/cats")
                .header("content-type", "application/json")
                .body(AxumBody::from(
                    json!({
                        "name": "Milo",
                        "age": 3,
                        "breed": " Siamese ",
                        "owner_email": "owner@example.com",
                        "tags": ["indoor", "playful"],
                        "collar": { "color": "violet" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    assert!(create_res.headers().contains_key("x-response-time-ms"));
    assert!(create_res.headers().contains_key("server-timing"));
    assert_eq!(
        create_res.headers().get("x-vanta-middleware").unwrap(),
        "active"
    );

    // Verify EventBus, QueueService, and WsGateway received updates
    assert_eq!(jobs.events_seen.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(queue.process_next().await);
    assert_eq!(jobs.jobs_processed.load(std::sync::atomic::Ordering::Relaxed), 1);
    let ws_msg = ws_rx.recv().await.unwrap();
    assert_eq!(ws_msg.event, "cat.created");

    // 6. List + Get by ID + ParseIntPipe validation
    let (list_status, list_json) = read_json(
        router
            .clone()
            .oneshot(Request::builder().uri("/cats").body(AxumBody::empty()).unwrap())
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(list_status, StatusCode::OK);
    assert_eq!(list_json.as_array().unwrap().len(), 1);
    assert_eq!(list_json[0]["breed"], "Siamese");

    let (bad_id_status, _) = read_json(
        router
            .clone()
            .oneshot(Request::builder().uri("/cats/not-a-number").body(AxumBody::empty()).unwrap())
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(bad_id_status, StatusCode::BAD_REQUEST);

    // 7. Storage upload + download
    let (up_status, up_json) = read_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/cats/1/avatar")
                    .header("content-type", "application/json")
                    .body(AxumBody::from(json!({ "content": "milo-png-data" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(up_status, StatusCode::OK);
    assert_eq!(up_json["storedBytes"], 13);

    let dl_res = router
        .clone()
        .oneshot(Request::builder().uri("/cats/1/avatar").body(AxumBody::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(dl_res.status(), StatusCode::OK);

    // 8. RolesGuard rejects DELETE without x-role: admin, allows with x-role: admin
    let (forbid_status, _) = read_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/cats/1")
                    .body(AxumBody::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(forbid_status, StatusCode::FORBIDDEN);

    let (del_status, del_json) = read_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/cats/1")
                    .header("x-role", "admin")
                    .body(AxumBody::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(del_status, StatusCode::OK);
    assert_eq!(del_json["deleted"], true);

    // 9. SSE stream endpoint
    let sse_res = router
        .oneshot(
            Request::builder()
                .uri("/cats/events/stream")
                .body(AxumBody::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.status(), StatusCode::OK);
}
