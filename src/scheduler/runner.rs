use crate::{
    db::{LegacyNotificationTimesStore, NotificationStore, UserStore},
    models::{
        legacy::LegacyNotificationTimes,
        notification::{Notification, NotificationStatus},
    },
    scheduler::{utils::local_today, NotificationScheduler},
};
use anyhow::Result;
use mongodb::bson::oid::ObjectId;

pub async fn run_scheduler<S, T>(
    ctx: &S,
    scheduler: &mut T,
    notification_count: i64,
) -> Result<()>
where
    S: UserStore + NotificationStore + LegacyNotificationTimesStore,
    T: NotificationScheduler,
{
    tracing::debug!("finding schedulable users");
    let users = ctx.find_schedulable_users().await?;
    tracing::debug!("found {} schedulable users", users.len());

    let now = scheduler.now();

    for user in users {
        tracing::debug!("processing user");
        if user.validate_timezone().is_err() {
            tracing::debug!("user timezone is invalid, skipping scheduling");
            continue;
        }

        let today = match local_today(user.timezone(), &now) {
            Ok(date) => date,
            Err(e) => {
                tracing::warn!("unable to compute today's date for user, skipping: {}", e);
                continue;
            }
        };
        tracing::debug!("today is {:?} for user", today);

        let notifications = ctx
            .find_many_notifications_by_user_and_date(&user, today)
            .await?;
        tracing::debug!("found {} notifications for today", notifications.len());

        // Partition today's notifications into two buckets:
        //   - to_cancel: Pending with wrong timezone, or Canceled — need to be replaced
        //   - active: Pending (correct tz) + InFlight + leaf statuses — count against quota
        let mut to_cancel: Vec<Notification> = Vec::new();
        let mut active_count: i64 = 0;

        for n in notifications {
            match n.status {
                NotificationStatus::Pending if n.timezone_when_scheduled != user.timezone() => {
                    to_cancel.push(n);
                }
                NotificationStatus::Canceled => {
                    to_cancel.push(n);
                }
                NotificationStatus::Pending
                | NotificationStatus::InFlight
                | NotificationStatus::Sent
                | NotificationStatus::PartialFailure
                | NotificationStatus::Failed
                | NotificationStatus::SentNoReceipts => {
                    active_count += 1;
                }
            }
        }

        tracing::debug!(
            "active: {}, to_cancel: {}",
            active_count,
            to_cancel.len()
        );

        let canceled: Vec<Notification> = to_cancel
            .into_iter()
            .map(|mut n| {
                n.status = NotificationStatus::Canceled;
                n
            })
            .collect();
        tracing::debug!("canceling {} notifications", canceled.len());
        ctx.update_many_notifications(canceled).await?;

        let remaining = notification_count - active_count;
        tracing::debug!(
            "remaining slots to schedule: {} (count={}, active={})",
            remaining,
            notification_count,
            active_count
        );

        if remaining <= 0 {
            tracing::debug!("user already has enough notifications, skipping");
            continue;
        }

        let scheduled_times = match scheduler.schedule_for_user(&user, remaining) {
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
