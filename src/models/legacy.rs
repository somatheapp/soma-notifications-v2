use anyhow::{Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{notification::Notification, user::User};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LegacyNotificationTimes {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub notifications: Vec<ObjectId>,
    pub user: ObjectId,
    pub uuid: String,
    #[serde(with = "mongodb::bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub start: DateTime<Utc>,
    #[serde(with = "mongodb::bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub end: DateTime<Utc>,
    #[serde(with = "chrono_vec_datetime_as_bson_datetime")]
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

mod chrono_vec_datetime_as_bson_datetime {
    use chrono::{DateTime, Utc};
    use mongodb::bson::serde_helpers::chrono_datetime_as_bson_datetime;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(values: &[DateTime<Utc>], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        // We define a local wrapper to use the single-item serializer in a loop
        #[derive(Serialize)]
        struct Wrapper<'a>(#[serde(with = "chrono_datetime_as_bson_datetime")] &'a DateTime<Utc>);

        let wrapped: Vec<Wrapper> = values.iter().map(Wrapper).collect();
        wrapped.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<DateTime<Utc>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Wrapper(#[serde(with = "chrono_datetime_as_bson_datetime")] DateTime<Utc>);

        let wrapped: Vec<Wrapper> = Vec::deserialize(deserializer)?;
        Ok(wrapped.into_iter().map(|w| w.0).collect())
    }
}
