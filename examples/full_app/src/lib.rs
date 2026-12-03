pub mod app_module;
pub mod cats;
pub mod common;
pub mod config;
pub mod health;
pub mod jobs;

use vanta::prelude::*;

use app_module::AppModule;
use config::AppSettings;

/// Builds a configured [`VantaApplication`] ready for either `.listen(...)` or `.into_router()`.
pub async fn build_app() -> Result<VantaApplication, CoreError> {
    let mut app = VantaFactory::create::<AppModule>().await?;
    app.enable_cors(CorsOptions::permissive());
    app.enable_shutdown_hooks();

    let settings = app.context().get::<AppSettings>().await?;
    let cfg = settings.load().map_err(|e| CoreError::BootstrapFailed(e.to_string()))?;
    let _ = cfg;

    Ok(app)
}
