use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use vanta::events::EventBus;
use vanta::health::HealthService;
use vanta::prelude::*;
use vanta::queue::QueueService;
use vanta::schedule::SchedulerService;

use crate::cats::service::CatCreatedEvent;
use crate::health::CatsCatalogIndicator;

/// Background coordinator wiring event subscribers, job handlers, health indicators, and scheduled tasks.
#[derive(Injectable)]
#[hooks(on_module_init, on_application_shutdown)]
pub struct JobsCoordinator {
    #[inject(Arc::new(AtomicUsize::new(0)))]
    pub events_seen: Arc<AtomicUsize>,
    #[inject(Arc::new(AtomicUsize::new(0)))]
    pub jobs_processed: Arc<AtomicUsize>,
    events: Arc<EventBus>,
    queue: Arc<QueueService>,
    scheduler: Arc<SchedulerService>,
    health: Arc<HealthService>,
}

impl OnModuleInit for JobsCoordinator {
    fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            self.health.register(Arc::new(CatsCatalogIndicator)).await;

            let seen = Arc::clone(&self.events_seen);
            self.events
                .subscribe::<CatCreatedEvent, _, _>(move |_event| {
                    let s = Arc::clone(&seen);
                    async move {
                        s.fetch_add(1, Ordering::Relaxed);
                    }
                })
                .await;

            let processed = Arc::clone(&self.jobs_processed);
            self.queue
                .register_handler("cat_welcome", move |_job| {
                    let p = Arc::clone(&processed);
                    async move {
                        p.fetch_add(1, Ordering::Relaxed);
                        Ok(())
                    }
                })
                .await;

            let queue_ref = Arc::clone(&self.queue);
            self.scheduler
                .schedule_interval("process_cat_jobs", Duration::from_secs(5), move || {
                    let q = Arc::clone(&queue_ref);
                    async move {
                        while q.process_next().await {}
                    }
                })
                .await;

            Ok(())
        })
    }
}

impl OnApplicationShutdown for JobsCoordinator {
    fn on_application_shutdown(&self, _signal: Option<&str>) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            self.scheduler.shutdown().await;
            Ok(())
        })
    }
}

#[module(
    providers = [JobsCoordinator],
    exports = [JobsCoordinator],
)]
pub struct JobsModule;
