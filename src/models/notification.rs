use bson::serde_helpers::datetime::FromChrono04DateTime;
use chrono::{DateTime, NaiveDate, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use std::fmt;

use crate::models::user::User;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationStatus {
    Pending,
    InFlight,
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
            NotificationStatus::Canceled => write!(f, "canceled"),
            NotificationStatus::Failed => write!(f, "failed"),
            NotificationStatus::Sent => write!(f, "sent"),
            NotificationStatus::PartialFailure => write!(f, "partial-failure"),
            NotificationStatus::SentNoReceipts => write!(f, "sent-no-receipts"),
        }
    }
}

#[serde_as]
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub user: ObjectId,
    #[serde_as(as = "FromChrono04DateTime")]
    pub scheduled_time: DateTime<Utc>,
    // Lease mechanism: prevents duplicate processing, enables crash recovery & horizontal scaling
    #[serde_as(as = "Option<FromChrono04DateTime>")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
