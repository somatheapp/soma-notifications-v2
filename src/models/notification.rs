use chrono::{DateTime, NaiveDate, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::models::user::User;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NotificationStatus {
    Pending,
    InFlight,
    Completed,
    Canceled,
    Failed,
}

impl fmt::Display for NotificationStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            NotificationStatus::Pending => write!(f, "pending"),
            NotificationStatus::InFlight => write!(f, "in-flight"),
            NotificationStatus::Completed => write!(f, "completed"),
            NotificationStatus::Canceled => write!(f, "cancelled"),
            NotificationStatus::Failed => write!(f, "failed"),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub user: ObjectId,
    pub scheduled_time: DateTime<Utc>,
    pub local_date: NaiveDate,
    pub timezone_when_scheduled: String,
    pub status: NotificationStatus,
    pub ticket: Option<String>,
}

impl Notification {
    pub fn new(user: &User, scheduled_time: DateTime<Utc>) -> Self {
        Self {
            id: None,
            user: user.id(),
            scheduled_time,
            local_date: user.local_date(),
            timezone_when_scheduled: String::from(user.timezone()),
            status: NotificationStatus::Pending,
            ticket: None,
        }
    }
}
