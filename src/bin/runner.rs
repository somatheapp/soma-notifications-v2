use anyhow::Result;
use notifications_v2::{
    db::DatabaseContext,
    push_service::ExpoPushService,
    runner::send_notifications,
};
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv()?;
    let uri = env::var("MONGODB_URI")?;
    let db_name = env::var("MONGODB_DATABASE")?;
    let ctx = DatabaseContext::new(&uri, &db_name).await?;
    let expo_token = env::var("EXPO_ACCESS_TOKEN")?;
    let push_service = ExpoPushService::new(&expo_token);

    send_notifications(ctx, push_service).await?;

    Ok(())
}
