use crate::{
    db::{LegacyNotificationTimesStore, NotificationStore, UserStore},
    models::{
        legacy::LegacyNotificationTimes,
        notification::{Notification, NotificationStatus},
    },
    scheduler::NotificationScheduler,
};
use anyhow::Result;
use bson::oid::ObjectId;

pub async fn run_scheduler<S, T>(
    ctx: &S,
    scheduler: &mut T,
    study_name: &str,
    notification_count: i64,
) -> Result<()>
where
    S: UserStore + NotificationStore + LegacyNotificationTimesStore,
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

        let scheduled_times = scheduler.schedule_for_user(&user, notification_count)?;

        let notifications: Vec<Notification> = scheduled_times
            .iter()
            .map(|&d| {
                // NOTE(@broarr): We pregenerate the ID here so we can link these notifications
                //   to the legacy notification times struct
                let mut n = Notification::new(&user, d);
                n.id = Some(ObjectId::new());
                n
            })
            .collect();

        let legacy_notification_times = LegacyNotificationTimes::new(&user, &notifications)?;

        ctx.insert_many_notifications(notifications).await?;
        ctx.insert_one_legacy_notification_times(&legacy_notification_times)
            .await?;
    }

    Ok(())
}
