use crate::models::{notification::Notification, user::User};
use anyhow::Result;
use chrono_tz::Tz;
use expo_push_notification_client::{Expo, ExpoClientOptions, ExpoPushMessage, ExpoPushTicket};

pub struct PushResult {
    pub receipt_ids: Vec<String>,
    pub has_errors: bool,
}

#[allow(async_fn_in_trait)]
pub trait PushService {
    async fn send(&self, user: &User, payload: &Notification) -> Result<PushResult>;
}

pub struct ExpoPushService {
    expo: Expo,
}

impl ExpoPushService {
    #[must_use] 
    pub fn new(access_token: &str) -> Self {
        ExpoPushService {
            expo: Expo::new(ExpoClientOptions {
                access_token: Some(String::from(access_token)),
            }),
        }
    }
}

impl PushService for ExpoPushService {
    async fn send(&self, user: &User, payload: &Notification) -> Result<PushResult> {
        let tokens = user.push_tokens();

        // TODO(@broarr): Should this be a utility function? It's annoying because it needs
        //   both the user and the notification to generate the formatted string. Who should
        //   own this functionality? Pure function somewhere?
        let user_tz: Tz = user.timezone().parse()?;
        let end_time_utc = payload.scheduled_time + user.window();
        let end_time_local = end_time_utc.with_timezone(&user_tz);
        let end_time_formatted = end_time_local.time().format("%I:%M %p").to_string();

        let title = "SOMA";
        let body = format!("It's time for your random check-in! You have until {end_time_formatted} to complete your random check-in");
        let message = ExpoPushMessage::builder(tokens.to_vec())
            .title(title)
            .body(body)
            .build();

        let tickets = self.expo.send_push_notifications(message).await?;

        let mut has_errors = false;

        let receipt_ids = tickets
            .into_iter()
            .filter_map(|t| match t {
                ExpoPushTicket::Ok(t) => Some(String::from(t.id)),
                ExpoPushTicket::Error(_e) => {
                    has_errors = true;
                    None
                }
            })
            .collect::<Vec<String>>();

        Ok(PushResult {
            receipt_ids,
            has_errors,
        })
    }
}
