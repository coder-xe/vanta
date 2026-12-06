use full_app::build_app;
use full_app::config::AppSettings;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = build_app().await?;

    let settings = app.context().get::<AppSettings>().await?;
    let cfg = settings.load()?;
    let host = std::env::var("APP_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let addr = format!("{host}:{}", cfg.port);

    let graph = app.inspect_graph();
    println!(
        "Booted {} ({}) with {} modules — Swagger UI at http://{addr}/api",
        cfg.name,
        cfg.env,
        graph.modules.len(),
    );

    app.listen(&addr).await?;
    Ok(())
}
