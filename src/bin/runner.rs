use anyhow::Result;
use notifications_v2::{
    db::DatabaseContext, push_service::ExpoPushService, runner::send_notifications,
};
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv()?;
    let uri = env::var("MONGODB_URI")?;
    let ctx = DatabaseContext::new(&uri).await?;
    let push_service = ExpoPushService::default();

    send_notifications(ctx, push_service).await?;

    Ok(())
}
