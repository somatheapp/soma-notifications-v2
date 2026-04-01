use chrono::{DateTime, NaiveDate, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::models::user::User;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationStatus {
    Pending,
    InFlight,
    Completed,
    Canceled,
    Sent,
    PartialFailure,
    Failed,
    SentNoReceipts,
}

impl fmt::Display for NotificationStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            NotificationStatus::Pending => write!(f, "pending"),
            NotificationStatus::InFlight => write!(f, "in-flight"),
            NotificationStatus::Completed => write!(f, "completed"),
            NotificationStatus::Canceled => write!(f, "canceled"),
            NotificationStatus::Failed => write!(f, "failed"),
            NotificationStatus::Sent => write!(f, "sent"),
            NotificationStatus::PartialFailure => write!(f, "partial-failure"),
            NotificationStatus::SentNoReceipts => write!(f, "sent-no-receipts"),
        }
    }
}

mod bson_datetime_option {
    use chrono::{DateTime, Utc};
    use mongodb::bson::DateTime as BsonDateTime;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(value: &Option<DateTime<Utc>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(dt) => BsonDateTime::from_chrono(*dt).serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<DateTime<Utc>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt: Option<BsonDateTime> = Option::deserialize(deserializer)?;
        Ok(opt.map(|bson_dt| bson_dt.to_chrono()))
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub user: ObjectId,
    #[serde(with = "mongodb::bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub scheduled_time: DateTime<Utc>,
    // Lease mechanism: prevents duplicate processing, enables crash recovery & horizontal scaling
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "bson_datetime_option"
    )]
    pub lease_time: Option<DateTime<Utc>>,
    pub local_date: NaiveDate,
    pub timezone_when_scheduled: String,
    pub status: NotificationStatus,
    pub receipt_ids: Vec<String>,
}

impl Notification {
    pub fn new(user: &User, scheduled_time: DateTime<Utc>) -> Self {
        // Calculate local_date from the scheduled_time in the user's timezone
        // This ensures the local_date matches when the notification is actually scheduled
        let timezone: chrono_tz::Tz = user.timezone().parse().expect("invalid timezone");
        let local_datetime = scheduled_time.with_timezone(&timezone);
        let local_date = local_datetime.date_naive();

        Self {
            id: None,
            user: user.id(),
            scheduled_time,
            lease_time: None,
            local_date,
            timezone_when_scheduled: String::from(user.timezone()),
            status: NotificationStatus::Pending,
            receipt_ids: Vec::new(),
        }
    }
}
