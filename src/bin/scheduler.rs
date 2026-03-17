use anyhow::Result;
use notifications_v2::{
    db::{DatabaseContext, NotificationStore, UserStore},
    models::notification::{Notification, NotificationStatus},
    scheduler::{NotificationScheduler, RandomWindowScheduler},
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
        .find_many_unscheduled_users(study_name, notification_count)
        .await?;

    for user in users {
        let notifications = ctx.find_many_notifications_by_user(&user).await?;
        let (invalid, _valid): (Vec<Notification>, Vec<Notification>) =
            notifications.into_iter().partition(|n| {
                n.status == NotificationStatus::Pending
                    && n.timezone_when_scheduled != user.timezone()
            });

        let canceled_notifications: Vec<Notification> = invalid
            .into_iter()
            .map(|mut n| {
                n.status = NotificationStatus::Canceled;
                n
            })
            .collect();

        ctx.update_many_notifications(canceled_notifications)
            .await?;

        let notifications = scheduler
            .schedule_for_user(&user, notification_count)?
            .iter()
            .map(|&d| Notification::new(&user, d))
            .collect();

        ctx.insert_many_notifications(notifications).await?;
    }

    Ok(())
}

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
