use anyhow::Result;
use crate::{
    db::{NotificationStore, UserStore},
    models::notification::NotificationStatus,
    push_service::{PushResult, PushService},
};

const MAX_NOTIFICATIONS_PER_RUN: usize = 2000;

pub async fn send_notifications<S, P>(ctx: S, push_service: P) -> Result<()>
where
    S: UserStore + NotificationStore,
    P: PushService,
{
    println!("Starting send_notifications loop");
    let mut processed = 0usize;
    while processed < MAX_NOTIFICATIONS_PER_RUN {
        let Some(mut notification) = ctx.find_one_pending_notification().await? else {
            break;
        };
        println!("Found notification: {:?}", notification.id);
        let Some(user) = ctx.find_user(&notification.user).await? else {
            notification.status = NotificationStatus::Failed;
            ctx.update_one_notification(&notification).await?;
            continue;
        };

        if user.validate_timezone().is_err() {
            notification.status = NotificationStatus::Failed;
            ctx.update_one_notification(&notification).await?;
            continue;
        }

        if notification.timezone_when_scheduled != user.timezone() {
            notification.status = NotificationStatus::Canceled;
            ctx.update_one_notification(&notification).await?;
            continue;
        }

        let PushResult {
            has_errors,
            receipt_ids,
        } = push_service.send(&user, &notification).await?;

        let has_ids = !receipt_ids.is_empty();
        let status = match (has_errors, has_ids) {
            (false, true) => NotificationStatus::Sent,
            (true, true) => NotificationStatus::PartialFailure,
            (true, false) => NotificationStatus::Failed,
            (false, false) => {
                // Edge case: Push service reported success but returned no receipt IDs.
                // This shouldn't happen in normal operation.
                // TODO: Add logging here to track frequency of this case
                NotificationStatus::SentNoReceipts
            }
        };

        notification.status = status;
        notification.receipt_ids = receipt_ids;

        ctx.update_one_notification(&notification).await?;
        processed += 1;
    }

    Ok(())
}
