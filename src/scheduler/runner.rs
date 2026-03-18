use anyhow::Result;
use crate::{
    db::{NotificationStore, UserStore},
    models::notification::{Notification, NotificationStatus},
    scheduler::NotificationScheduler,
};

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
        if user.validate_timezone().is_err() {
            continue;
        }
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

        let scheduled_times = scheduler
            .schedule_for_user(&user, notification_count)?;

        let notifications = scheduled_times
            .iter()
            .map(|&d| Notification::new(&user, d))
            .collect();

        ctx.insert_many_notifications(notifications).await?;
    }

    Ok(())
}
