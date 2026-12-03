use std::sync::Arc;

use axum::Json;
use vanta::health::{HealthModule, HealthReport, HealthService};
use vanta::prelude::*;

#[derive(vanta::HealthIndicator)]
pub struct CatsCatalogIndicator;

#[controller("/health")]
pub struct HealthController {
    health: Arc<HealthService>,
}

#[routes]
impl HealthController {
    #[get("/")]
    async fn check(&self) -> Json<HealthReport> {
        Json(self.health.check_all().await)
    }
}

#[module(
    imports = [HealthModule],
    controllers = [HealthController],
)]
pub struct HealthFeatureModule;
