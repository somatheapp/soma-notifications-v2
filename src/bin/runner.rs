use anyhow::Result;
use notifications_v2::{
    db::DatabaseContext, push_service::ExpoPushService, runner::send_notifications,
};
use std::env;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{fmt, EnvFilter};

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(EnvFilter::from_default_env())
        .init();

    tracing::info!("start scheduler");

    tracing::debug!("constructing database context");
    let uri = env::var("MONGODB_URI")?;
    let ctx = DatabaseContext::new(&uri).await?;
    let push_service = ExpoPushService::default();

    send_notifications(ctx, push_service).await?;

    Ok(())
}
