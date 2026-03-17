use crate::models::Notification;
use anyhow::Result;
use expo_push_notification_client::{Expo, ExpoClientOptions, ExpoPushMessage, ExpoPushTicket};

#[allow(async_fn_in_trait)]
pub trait PushService {
    async fn send(&self, token: &str, payload: &Notification) -> Result<ExpoPushTicket>;
}

pub struct ExpoPushService {
    expo: Expo,
}

impl ExpoPushService {
    fn new(access_token: &str) -> Self {
        ExpoPushService {
            expo: Expo::new(ExpoClientOptions {
                access_token: Some(String::from(access_token)),
            }),
        }
    }
}

impl PushService for ExpoPushService {
    async fn send(&self, token: &str, payload: &Notification) -> Result<ExpoPushTicket> {
        todo!("Implement the send logic for the notification")
    }
}
