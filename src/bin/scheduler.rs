use anyhow::Result;
use notifications_v2::{
    db::DatabaseContext,
    scheduler::{runner::run_scheduler, RandomWindowScheduler},
};
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv()?;

    let notification_count = env::var("DAILY_NOTIFICATION_COUNT")?.parse()?;
    let study_name = env::var("STUDY_NAME")?;

    let uri = env::var("MONGODB_URI")?;
    let db_name = env::var("MONGODB_DATABASE")?;
    let ctx = DatabaseContext::new(&uri, &db_name).await?;
    let mut scheduler = RandomWindowScheduler::default();

    run_scheduler(&ctx, &mut scheduler, &study_name, notification_count).await?;

    Ok(())
}
