use anyhow::Result;
use expo_push_notification_client::ExpoPushTicket;
use mongodb::bson::oid::ObjectId;
use notifications_v2::{
    db::{DatabaseContext, NotificationStore, UserStore},
    models::notification::NotificationStatus,
    push_service::{ExpoPushService, PushService},
};
use std::env;

async fn send_notifications<S, P>(ctx: S, push_service: P) -> Result<()>
where
    S: UserStore + NotificationStore,
    P: PushService,
{
    let mut _tickets: Vec<(ObjectId, ExpoPushTicket)> = Vec::new();

    while let Some(mut notification) = ctx.find_one_pending_notification().await? {
        let Some(user) = ctx.find_user(&notification.user).await? else {
            // todo!("add logging here for notifications with no user");
            continue;
        };

        if notification.timezone_when_scheduled != user.timezone() {
            notification.status = NotificationStatus::Canceled;
            ctx.update_one_notification(&notification).await?;
            continue;
        }

        let _ticket = push_service.send(user.push_tokens(), &notification).await?;
        // tickets.push((notification.id, ticket));

        // ctx.update_notification_status(&notification, result)
        //     .await?;
    }

    for _ticket in _tickets {
        todo!("look up notification status via the ticket number");
        // todo!("associate the ticket to the notification");
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let uri = env::var("MONGODB_URI")?;
    let db_name = env::var("MONGODB_DATABASE")?;
    let ctx = DatabaseContext::new(&uri, &db_name).await?;
    let push_service = ExpoPushService::new("testing");

    send_notifications(ctx, push_service).await?;

    Ok(())
}
