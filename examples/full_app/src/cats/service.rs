use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::json;
use vanta::database::DatabaseService;
use vanta::events::EventBus;
use vanta::prelude::*;
use vanta::queue::{QueueService, RetryPolicy};
use vanta::redis::RedisService;
use vanta::resilience::{CircuitState, ResilienceService};
use vanta::seaorm::{InMemoryRepository, SeaOrmService};
use vanta::storage::StorageService;
use vanta::throttler::ThrottlerService;
use vanta::ws::{WsGateway, WsMessage};

use super::dto::{CreateCatDto, UpdateCatDto};
use super::entity::Cat;

#[derive(Debug, Clone, Serialize)]
pub struct CatCreatedEvent {
    pub id: u64,
    pub name: String,
}

use serde::Serialize;

#[vanta::resilient]
async fn normalize_breed(raw: &str) -> String {
    raw.trim().to_string()
}

#[derive(Injectable)]
#[hooks(on_module_init, on_application_shutdown)]
pub struct CatsService {
    #[inject(AtomicU64::new(1))]
    next_id: AtomicU64,
    #[inject(InMemoryRepository::new())]
    repo: InMemoryRepository<Cat>,
    db: Arc<DatabaseService>,
    seaorm: Arc<SeaOrmService>,
    redis: Arc<RedisService>,
    storage: Arc<StorageService>,
    events: Arc<EventBus>,
    queue: Arc<QueueService>,
    ws: Arc<WsGateway>,
    throttler: Arc<ThrottlerService>,
    resilience: Arc<ResilienceService>,
}

impl OnModuleInit for CatsService {
    fn on_module_init(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            self.db.health_check().await?;
            self.seaorm.record_migration("001_create_cats_table").await;
            Ok(())
        })
    }
}

impl OnApplicationShutdown for CatsService {
    fn on_application_shutdown(&self, _signal: Option<&str>) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            self.redis.del("cats:list").await;
            Ok(())
        })
    }
}

impl CatsService {
    pub async fn create(&self, dto: CreateCatDto) -> Result<Cat, HttpException> {
        if !self.throttler.check("cats:create").await {
            return Err(HttpException::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Rate limit exceeded for creating cats",
            ));
        }

        if self.resilience.breaker().state().await == CircuitState::Open {
            return Err(HttpException::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "Service circuit breaker is open",
            ));
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cat = Cat {
            id,
            name: dto.name,
            age: dto.age,
            breed: normalize_breed(&dto.breed).await,
            owner_email: dto.owner_email,
            tags: dto.tags.unwrap_or_default(),
            collar: dto.collar,
        };

        self.repo.save(id.to_string(), cat.clone()).await;
        self.resilience.breaker().record_success().await;

        // Invalidate cached list and cache individual item in Redis
        self.redis.del("cats:list").await;
        if let Ok(serialized) = serde_json::to_string(&cat) {
            self.redis
                .set(&format!("cats:{id}"), serialized, Some(Duration::from_secs(60)))
                .await;
        }

        // Emit domain event, enqueue welcome job, and broadcast to WebSocket room
        self.events
            .emit(CatCreatedEvent {
                id: cat.id,
                name: cat.name.clone(),
            })
            .await;

        self.queue
            .enqueue(
                "cat_welcome",
                json!({ "id": cat.id, "name": cat.name }),
                RetryPolicy::default(),
            )
            .await;

        self.ws
            .broadcast(WsMessage {
                room: "cats".to_string(),
                event: "cat.created".to_string(),
                payload: json!({ "id": cat.id, "name": cat.name }).to_string(),
            })
            .await;

        Ok(cat)
    }

    pub async fn find_all(&self) -> Vec<Cat> {
        if let Some(cached) = self.redis.get("cats:list").await
            && let Ok(cats) = serde_json::from_str::<Vec<Cat>>(&cached)
        {
            return cats;
        }

        let mut cats = self.repo.find_all().await;
        cats.sort_by_key(|c| c.id);
        if let Ok(json_str) = serde_json::to_string(&cats) {
            self.redis
                .set("cats:list", json_str, Some(Duration::from_secs(30)))
                .await;
        }
        cats
    }

    pub async fn find_one(&self, id: u64) -> Option<Cat> {
        let key = format!("cats:{id}");
        if let Some(cached) = self.redis.get(&key).await
            && let Ok(cat) = serde_json::from_str::<Cat>(&cached)
        {
            return Some(cat);
        }
        self.repo.find_by_id(&id.to_string()).await
    }

    pub async fn update(&self, id: u64, dto: UpdateCatDto) -> Option<Cat> {
        let mut cat = self.repo.find_by_id(&id.to_string()).await?;
        if let Some(name) = dto.name {
            cat.name = name;
        }
        if let Some(age) = dto.age {
            cat.age = age;
        }
        if let Some(breed) = dto.breed {
            cat.breed = normalize_breed(&breed).await;
        }
        self.repo.save(id.to_string(), cat.clone()).await;
        self.redis.del("cats:list").await;
        self.redis.del(&format!("cats:{id}")).await;
        Some(cat)
    }

    pub async fn remove(&self, id: u64) -> bool {
        let deleted = self.repo.delete(&id.to_string()).await;
        if deleted {
            self.redis.del("cats:list").await;
            self.redis.del(&format!("cats:{id}")).await;
        }
        deleted
    }

    pub async fn save_avatar(&self, id: u64, data: Vec<u8>) -> Result<usize, HttpException> {
        if self.find_one(id).await.is_none() {
            return Err(HttpException::not_found(format!("Cat {id} not found")));
        }
        let meta = self
            .storage
            .put(
                &format!("cats/{id}/avatar.txt"),
                data,
                Some("text/plain".to_string()),
            )
            .await
            .map_err(|e| HttpException::internal_server_error(e.to_string()))?;
        Ok(meta.size)
    }

    pub async fn get_avatar(&self, id: u64) -> Result<Vec<u8>, HttpException> {
        self.storage
            .get(&format!("cats/{id}/avatar.txt"))
            .await
            .map_err(|_| HttpException::not_found(format!("Avatar for cat {id} not found")))
    }
}
