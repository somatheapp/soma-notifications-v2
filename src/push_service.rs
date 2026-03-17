use crate::models::notification::Notification;
use anyhow::Result;
use expo_push_notification_client::{Expo, ExpoClientOptions, ExpoPushTicket};

#[allow(async_fn_in_trait)]
pub trait PushService {
    async fn send(&self, token: Vec<String>, payload: &Notification) -> Result<ExpoPushTicket>;
}

pub struct ExpoPushService {
    _expo: Expo,
}

impl ExpoPushService {
    pub fn new(access_token: &str) -> Self {
        ExpoPushService {
            _expo: Expo::new(ExpoClientOptions {
                access_token: Some(String::from(access_token)),
            }),
        }
    }
}

impl PushService for ExpoPushService {
    async fn send(&self, _token: Vec<String>, _payload: &Notification) -> Result<ExpoPushTicket> {
        todo!("Implement the send logic for the notification")
    }
}
