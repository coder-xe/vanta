use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use vanta::app::VantaFactory;
use vanta::config::{Config, ConfigModule, ConfigService};
use vanta::database::{DatabaseModule, DatabaseService};
use vanta::events::{EventBus, EventsModule};
use vanta::health::{HealthModule, HealthService, HealthStatus};
use vanta::openapi::{OpenApiModule, OpenApiOperation, OpenApiService};
use vanta::opentelemetry::{TelemetryModule, TelemetryService};
use vanta::prelude::*;
use vanta::queue::{QueueModule, QueueService, RetryPolicy};
use vanta::redis::{RedisModule, RedisService};
use vanta::resilience::{CircuitState, ResilienceModule, ResilienceService};
use vanta::schedule::{ScheduleModule, SchedulerService};
use vanta::seaorm::{Entity, InMemoryRepository, SeaOrmModule, SeaOrmService};
use vanta::server_timing::ServerTiming;
use vanta::static_files::{StaticFilesModule, StaticFilesService};
use vanta::storage::{StorageModule, StorageService};
use vanta::throttler::{ThrottlerModule, ThrottlerService};
use vanta::ws::{WsGateway, WsMessage, WsModule};

#[vanta::config(prefix = "TEST_APP")]
struct TestAppConfig {
    #[config(default = "vanta-test")]
    name: String,
    #[config(default = 8080u16)]
    port: u16,
    optional_flag: Option<bool>,
}

#[derive(Clone, vanta::Entity)]
#[seaorm(table_name = "users", primary_key = "user_id")]
struct UserEntity {
    id: String,
}

#[derive(vanta::HealthIndicator)]
struct DbIndicator;

#[vanta::resilient]
async fn sample_resilient_fn() -> &'static str {
    "ok"
}

#[module(
    imports = [
        ConfigModule,
        DatabaseModule,
        SeaOrmModule,
        RedisModule,
        StorageModule,
        EventsModule,
        QueueModule,
        ScheduleModule,
        WsModule,
        OpenApiModule,
        StaticFilesModule,
        ThrottlerModule,
        HealthModule,
        TelemetryModule,
        ResilienceModule,
    ]
)]
struct FullCompatAppModule;

#[tokio::test]
async fn all_new_modules_boot_and_work_together() {
    let ctx = VantaFactory::create_application_context::<FullCompatAppModule>()
        .await
        .expect("app context should boot with all new modules");

    // 1. Config + #[config]
    let cfg_svc = ctx.get::<ConfigService>().await.unwrap();
    cfg_svc.set_override("TEST_APP_PORT", "9090");
    let loaded = TestAppConfig::from_env(&cfg_svc).unwrap();
    assert_eq!(loaded.name, "vanta-test");
    assert_eq!(loaded.port, 9090);
    assert_eq!(loaded.optional_flag, None);

    // 2. Database + SeaORM + #[derive(Entity)]
    let db = ctx.get::<DatabaseService>().await.unwrap();
    db.health_check().await.unwrap();
    let seaorm = ctx.get::<SeaOrmService>().await.unwrap();
    seaorm.ping().await.unwrap();
    assert_eq!(UserEntity::table_name(), "users");
    assert_eq!(UserEntity::primary_key(), "user_id");
    let repo = InMemoryRepository::<UserEntity>::new();
    repo.save("1", UserEntity { id: "1".into() }).await;
    assert!(repo.find_by_id("1").await.is_some());

    // 3. Redis
    let redis = ctx.get::<RedisService>().await.unwrap();
    redis.set("session", "abc", Some(Duration::from_secs(60))).await;
    assert_eq!(redis.get("session").await.as_deref(), Some("abc"));

    // 4. Storage
    let storage = ctx.get::<StorageService>().await.unwrap();
    storage.put("hello.txt", b"world".to_vec(), None).await.unwrap();
    assert_eq!(storage.get("hello.txt").await.unwrap(), b"world");

    // 5. Events
    let events = ctx.get::<EventBus>().await.unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_clone = Arc::clone(&seen);
    events
        .subscribe::<String, _, _>(move |_ev| {
            let s = Arc::clone(&seen_clone);
            async move {
                s.fetch_add(1, Ordering::Relaxed);
            }
        })
        .await;
    events.emit("user.created".to_string()).await;
    assert_eq!(seen.load(Ordering::Relaxed), 1);

    // 6. Queue
    let queue = ctx.get::<QueueService>().await.unwrap();
    queue
        .register_handler("emails", |_job| async { Ok(()) })
        .await;
    queue
        .enqueue("emails", json!({"to": "a@b.com"}), RetryPolicy::default())
        .await;
    assert!(queue.process_next().await);
    assert_eq!(queue.pending_len().await, 0);

    // 7. Schedule
    let scheduler = ctx.get::<SchedulerService>().await.unwrap();
    assert_eq!(scheduler.task_count().await, 0);

    // 8. WebSocket Gateway
    let ws = ctx.get::<WsGateway>().await.unwrap();
    let mut rx = ws.join("lobby").await;
    let sent = ws
        .broadcast(WsMessage {
            room: "lobby".into(),
            event: "ping".into(),
            payload: "{}".into(),
        })
        .await;
    assert_eq!(sent, 1);
    assert_eq!(rx.recv().await.unwrap().event, "ping");

    // 9. OpenAPI, StaticFiles, ServerTiming, Throttler
    let openapi = ctx.get::<OpenApiService>().await.unwrap();
    let mut doc = openapi.document().clone();
    doc.add_operation(
        "/health",
        "GET",
        OpenApiOperation {
            summary: Some("Health check".into()),
            tags: vec!["system".into()],
            ..Default::default()
        },
    );
    assert!(doc.to_json().unwrap().contains("/health"));

    let static_files = ctx.get::<StaticFilesService>().await.unwrap();
    assert!(static_files.resolve_path("../secret").is_none());
    assert!(static_files.resolve_path("app.js").is_some());

    let mut timing = ServerTiming::new();
    timing.record("db", Some(Duration::from_millis(12)), Some("postgres".into()));
    assert!(timing.to_header_value().contains("db;dur=12.00;desc=\"postgres\""));

    let throttler = ctx.get::<ThrottlerService>().await.unwrap();
    assert!(throttler.check("client-1").await);

    // 10. Health, OpenTelemetry, Resilience
    let health = ctx.get::<HealthService>().await.unwrap();
    health.register(Arc::new(DbIndicator)).await;
    let report = health.check_all().await;
    assert_eq!(report.status, HealthStatus::Up);

    let telemetry = ctx.get::<TelemetryService>().await.unwrap();
    assert_eq!(telemetry.config().service_name, "vanta-app");

    let resilience = ctx.get::<ResilienceService>().await.unwrap();
    assert_eq!(resilience.breaker().state().await, CircuitState::Closed);
    assert_eq!(sample_resilient_fn().await, "ok");
}

#[tokio::test]
async fn controller_struct_attr_generates_injectable() {
    #[derive(Injectable)]
    struct CatsService;

    impl CatsService {
        fn list(&self) -> &'static str {
            "meow"
        }
    }

    #[derive(Injectable)]
    struct RolesGuard;

    impl CanActivate for RolesGuard {
        fn can_activate<'a>(
            &'a self,
            _ctx: &'a mut ExecutionContext,
        ) -> BoxFuture<'a, Result<bool, HttpException>> {
            Box::pin(async { Ok(true) })
        }
    }

    struct TestFilter;

    impl ExceptionFilter for TestFilter {
        fn catch<'a>(
            &'a self,
            _exception: &'a HttpException,
            _host: &'a ExecutionContext,
        ) -> BoxFuture<'a, Option<axum::response::Response>> {
            Box::pin(async { None })
        }
    }

    #[controller("/cats")]
    #[use_guard_providers(RolesGuard)]
    #[use_filters(TestFilter)]
    struct CatsController {
        cats_service: Arc<CatsService>,
    }

    #[routes]
    impl CatsController {
        #[get("/")]
        async fn find_all(&self) -> &'static str {
            self.cats_service.list()
        }
    }

    #[module(
        imports = [OpenApiModule],
        providers = [CatsService, RolesGuard],
        controllers = [CatsController]
    )]
    struct CatsModule;

    let ctx = VantaFactory::create_application_context::<CatsModule>()
        .await
        .expect("CatsModule should boot with #[controller] on struct");
    let ctrl = ctx.get::<CatsController>().await.unwrap();
    assert_eq!(ctrl.cats_service.list(), "meow");

    let openapi = ctx.get::<OpenApiService>().await.unwrap();
    let doc = openapi.document();
    assert!(doc.paths.contains_key("/cats"));
}

#[tokio::test]
async fn app_interceptor_provider_token_and_use_global_interceptor() {
    use axum::{body::Body as AxumBody, http::{Request, StatusCode}};
    use tower::ServiceExt;

    #[controller("/ping")]
    struct PingCtrl;

    #[routes]
    impl PingCtrl {
        #[get("/")]
        async fn ping(&self) -> &'static str {
            "pong"
        }
    }

    #[module(
        providers = [{ provide: APP_INTERCEPTOR, useClass: LoggingInterceptor }],
        controllers = [PingCtrl],
    )]
    struct AppTokenModule;

    let mut app = VantaFactory::create::<AppTokenModule>().await.unwrap();
    let router = app.into_router().await.unwrap();
    let res = router
        .oneshot(Request::builder().uri("/ping").body(AxumBody::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().contains_key("x-response-time-ms"));

    #[module(controllers = [PingCtrl])]
    struct PlainModule;

    let mut app2 = VantaFactory::create::<PlainModule>().await.unwrap();
    app2.use_global_interceptor(LoggingInterceptor);
    let router2 = app2.into_router().await.unwrap();
    let res2 = router2
        .oneshot(Request::builder().uri("/ping").body(AxumBody::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res2.status(), StatusCode::OK);
    assert!(res2.headers().contains_key("x-response-time-ms"));
}
