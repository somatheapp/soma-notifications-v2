use anyhow::Result;
use notifications_v2::{
    db::{DatabaseContext, NotificationStore, UserStore},
    models::Notification,
    scheduler::Scheduler,
};
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv()?;

    let daily_notification_count = env::var("DAILY_NOTIFICATION_COUNT")?.parse()?;
    let study_name = env::var("STUDY_NAME")?;

    let ctx = DatabaseContext::init().await?;
    let mut scheduler = Scheduler::default();

    let users = ctx
        .find_users_needing_schedule(&study_name, daily_notification_count)
        .await?;

    for user in users {
        let user_id = user.id();
        let correct_tz = user.timezone();

        // TODO(@broarr) - Add some logging here about number of cancelled records
        ctx.cancel_mismatched_jobs(user_id, correct_tz).await?;

        let notifications = scheduler
            .schedule_for_user(&user, daily_notification_count)?
            .iter()
            .map(|&d| Notification::new(&user, d))
            .collect();

        // TODO(@broarr) - Add some logging here for the number of created notifications
        ctx.bulk_insert_jobs(notifications).await?;
    }

    Ok(())
}
