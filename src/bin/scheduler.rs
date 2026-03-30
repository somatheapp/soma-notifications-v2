use anyhow::{Context, Result};
use notifications_v2::{
    db::DatabaseContext,
    scheduler::{runner::run_scheduler, RandomWindowScheduler},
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

    tracing::debug!("fetching environment variables");
    let notification_count = env::var("DAILY_NOTIFICATION_COUNT");
    let notification_count = match notification_count {
        Err(_) => {
            tracing::debug!("no daily notification count supplied, defaulting to 1");
            1
        }
        Ok(n) => n
            .parse()
            .context("daily notification count is not a number")?,
    };

    let study_name = env::var("STUDY_NAME").context("no study name provided")?;

    tracing::debug!("constructing database context");
    let uri = env::var("MONGODB_URI").context("no database connection string found")?;
    let ctx = DatabaseContext::new(&uri).await?;
    let mut scheduler = RandomWindowScheduler::default();

    run_scheduler(&ctx, &mut scheduler, &study_name, notification_count).await?;

    Ok(())
}
