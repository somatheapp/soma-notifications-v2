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
    notification_count: i64,
) -> Result<()>
where
    S: UserStore + NotificationStore + LegacyNotificationTimesStore,
    T: NotificationScheduler,
{
    tracing::debug!("finding unscheduled users");
    let users = ctx
        .find_many_unscheduled_users(notification_count)
        .await?;
    tracing::debug!("found {} unscheduled users", users.len());

    for user in users {
        tracing::debug!("new user");
        if user.validate_timezone().is_err() {
            tracing::debug!("user timezone is invalid, skipping scheduling");
            continue;
        }
        let notifications = ctx.find_many_notifications_by_user(&user).await?;
        tracing::debug!("found {} scheduled notifications", notifications.len());
        let (invalid, _valid): (Vec<Notification>, Vec<Notification>) =
            notifications.into_iter().partition(|n| {
                n.status == NotificationStatus::Pending
                    && n.timezone_when_scheduled != user.timezone()
            });
        tracing::debug!("found {} invalid scheduled notifications", invalid.len());

        let canceled_notifications: Vec<Notification> = invalid
            .into_iter()
            .map(|mut n| {
                n.status = NotificationStatus::Canceled;
                n
            })
            .collect();
        tracing::debug!("canceling {} notifications", canceled_notifications.len());

        ctx.update_many_notifications(canceled_notifications)
            .await?;
        tracing::debug!("notifications cancelled");

        let scheduled_times = match scheduler.schedule_for_user(&user, notification_count) {
            Ok(times) => times,
            Err(e) => {
                tracing::warn!("unable to schedule user, skipping: {}", e);
                continue;
            }
        };
        tracing::debug!("scheduled times {:?}", scheduled_times);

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
        tracing::debug!("scheduling {} notifications for user", notifications.len());

        let legacy_notification_times = LegacyNotificationTimes::new(&user, &notifications)?;
        tracing::debug!("building new legacy notification times struct");

        ctx.insert_many_notifications(notifications).await?;
        ctx.insert_one_legacy_notification_times(&legacy_notification_times)
            .await?;
        tracing::debug!("scheduling complete for user");
    }

    Ok(())
}
