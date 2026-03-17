use anyhow::Result;
use expo_push_notification_client::ExpoPushTicket;
use notifications_v2::db::{DatabaseContext, NotificationStore, UserStore};

#[tokio::main]
async fn main() -> Result<()> {
    let ctx = DatabaseContext::init().await?;
    let mut tickets: Vec<(ObjectId, ExpoPushTicket)> = Vec::new();

    while let Some(notification) = ctx.find_one_pending_notification().await? {
        let Some(user) = ctx.find_user(&notification.user).await? else {
            todo!("add logging here for notifications with no user");
            continue;
        };

        if notification.timezone_when_scheduled != user.timezone() {
            notification.cancel();
            ctx.update_notification(&notification).await?;
            continue;
        }

        let ticket = push_service.send(&notification).await?;
        tickets.push((notification.id, ticket));

        ctx.update_notification_status(&notification, result)
            .await?;
    }

    for ticket in tickets {
        todo!("look up notification status via the ticket number");
        todo!("associate the ticket to the notification");
    }

    Ok(())
}
