use anyhow::{Context, Result};
use bson::serde_helpers::datetime::FromChrono04DateTime;
use chrono::{DateTime, TimeZone, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use uuid::Uuid;

use crate::models::{notification::Notification, user::User};

#[serde_as]
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LegacyNotificationTimes {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub notifications: Vec<ObjectId>,
    pub user: ObjectId,
    pub uuid: String,
    #[serde_as(as = "FromChrono04DateTime")]
    pub start: DateTime<Utc>,
    #[serde_as(as = "FromChrono04DateTime")]
    pub end: DateTime<Utc>,
    #[serde_as(as = "Vec<FromChrono04DateTime>")]
    pub times: Vec<DateTime<Utc>>,
}

impl LegacyNotificationTimes {
    pub fn new(user: &User, notifications: &[Notification]) -> Result<Self> {
        let first_notification = notifications
            .first()
            .context("Cannot create LegacyNotificationTimes from empty notifications")?;

        let ids: Vec<ObjectId> = notifications.iter().filter_map(|n| n.id).collect();
        let times: Vec<DateTime<Utc>> = notifications.iter().map(|n| n.scheduled_time).collect();

        let tz: chrono_tz::Tz = user.timezone().parse()?;
        let start_time = user.start_time()?;
        let start_local = first_notification.local_date.and_time(start_time);
        let start_utc = tz
            .from_local_datetime(&start_local)
            .earliest()
            .context("could not convert local time to UTC")?
            .with_timezone(&Utc);

        let period_hours = user.period();
        let end_utc = start_utc + period_hours;

        Ok(Self {
            id: None,
            notifications: ids,
            user: user.id(),
            uuid: Uuid::new_v4().to_string(),
            start: start_utc,
            end: end_utc,
            times,
        })
    }
}
