use anyhow::Result;
use notifications_v2::{
    db::{DatabaseContext, NotificationStore, UserStore},
    models::Notification,
    scheduler::NotificationScheduler,
};
use std::env;

pub async fn run_scheduler<S, T>(
    ctx: &S,
    scheduler: &mut T,
    study_name: &str,
    notification_count: i64,
) -> Result<()>
where
    S: UserStore + NotificationStore,
    T: NotificationScheduler,
{
    let users = ctx
        .find_many_unscheduled_users(&study_name, notification_count)
        .await?;

    for user in users {
        let user_id = user.id();
        let correct_tz = user.timezone();

        // TODO(@broarr) - Add some logging here about number of cancelled records
        ctx.cancel_mismatched_notifications(user_id, correct_tz)
            .await?;

        let notifications = scheduler
            .schedule_for_user(&user, daily_notification_count)?
            .iter()
            .map(|&d| Notification::new(&user, d))
            .collect();

        // TODO(@broarr) - Add some logging here for the number of created notifications
        ctx.bulk_insert_notifications(notifications).await?;
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv()?;

    let daily_notification_count = env::var("DAILY_NOTIFICATION_COUNT")?.parse()?;
    let study_name = env::var("STUDY_NAME")?;

    let ctx = DatabaseContext::init().await?;
    let mut scheduler = RandomWindowScheduler::default();

    run_scheduler(&ctx, &mut scheduler, &study_name, notification_count).await?;

    Ok(())
}
