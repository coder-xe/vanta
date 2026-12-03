use vanta::config::ConfigModule;
use vanta::database::DatabaseModule;
use vanta::events::EventsModule;
use vanta::openapi::OpenApiModule;
use vanta::opentelemetry::TelemetryModule;
use vanta::prelude::*;
use vanta::queue::QueueModule;
use vanta::redis::RedisModule;
use vanta::resilience::ResilienceModule;
use vanta::schedule::ScheduleModule;
use vanta::seaorm::SeaOrmModule;
use vanta::static_files::StaticFilesModule;
use vanta::storage::StorageModule;
use vanta::throttler::ThrottlerModule;
use vanta::ws::WsModule;

use crate::cats::CatsModule;
use crate::common::interceptors::ServerTimingInterceptor;
use crate::config::AppSettings;
use crate::health::HealthFeatureModule;
use crate::jobs::JobsModule;

#[module(
    imports = [
        ConfigModule,
        ValidationModule,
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
        TelemetryModule,
        ResilienceModule,
        HealthFeatureModule,
        CatsModule,
        JobsModule,
    ],
    providers = [
        AppSettings,
        { provide: APP_INTERCEPTOR, useClass: LoggingInterceptor },
        { provide: APP_INTERCEPTOR, useClass: ServerTimingInterceptor },
    ],
    exports = [AppSettings],
)]
pub struct AppModule;
