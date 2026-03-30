use crate::{
    db::{NotificationStore, UserStore},
    models::notification::NotificationStatus,
    push_service::{PushResult, PushService},
};
use anyhow::Result;

const MAX_NOTIFICATIONS_PER_RUN: usize = 2000;

pub async fn send_notifications<S, P>(ctx: S, push_service: P) -> Result<()>
where
    S: UserStore + NotificationStore,
    P: PushService,
{
    tracing::info!("starting send loop");
    let mut processed: usize = 0;
    while processed < MAX_NOTIFICATIONS_PER_RUN {
        tracing::debug!(
            "processed {} of {} notifications",
            processed + 1,
            MAX_NOTIFICATIONS_PER_RUN
        );

        tracing::debug!("claiming notification");
        let Some(mut notification) = ctx.find_one_pending_notification().await? else {
            tracing::debug!("no more pending notifications to be claimed");
            break;
        };

        tracing::debug!("found notification: {:?}", notification.id);
        let Some(user) = ctx.find_user(&notification.user).await? else {
            tracing::error!("notification has an invalid user, marking failed");
            notification.status = NotificationStatus::Failed;
            ctx.update_one_notification(&notification).await?;
            continue;
        };

        if user.validate_timezone().is_err() {
            tracing::error!("user timezone is invalid, marking failed");
            notification.status = NotificationStatus::Failed;
            ctx.update_one_notification(&notification).await?;
            continue;
        }

        if notification.timezone_when_scheduled != user.timezone() {
            tracing::info!("user changed timezone since scheduler ran, marking canceled");
            notification.status = NotificationStatus::Canceled;
            ctx.update_one_notification(&notification).await?;
            continue;
        }

        tracing::debug!("sending notification");
        let PushResult {
            has_errors,
            receipt_ids,
        } = push_service.send(&user, &notification).await?;
        tracing::info!("notification sent");

        let has_ids = !receipt_ids.is_empty();
        let status = match (has_errors, has_ids) {
            (false, true) => NotificationStatus::Sent,
            (true, true) => NotificationStatus::PartialFailure,
            (true, false) => NotificationStatus::Failed,
            (false, false) => {
                // Edge case: Push service reported success but returned no receipt IDs.
                // This shouldn't happen in normal operation.
                tracing::error!("push service reported success, but returned no receipt IDs");
                NotificationStatus::SentNoReceipts
            }
        };

        notification.status = status;
        notification.receipt_ids = receipt_ids;

        tracing::debug!("updating notification status and receipt ids");
        ctx.update_one_notification(&notification).await?;
        processed += 1;
    }

    Ok(())
}
