use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum NotificationJobStatus {
    Pending,
    Completed,
    Cancelled,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct NotificationJob {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    id: String,
    user: ObjectId,
    scheduled_time: DateTime<Utc>,
    local_date: NaiveDate,
    timezone_when_scheduled: String,
    status: NotificationJobStatus,
}

impl NotificationJob {
    pub fn new(
        user: String,
        scheduled_time: DateTime<Utc>,
        local_date: NaiveDate,
        timezone_when_scheduled: String,
    ) -> Self {
        Self {
            user,
            scheduled_time,
            local_date,
            timezone_when_scheduled,
            status: NotificationJobStatus::Pending,
        }
    }

    pub fn complete(&mut self) {
        self.status = NotificationJobStatus::Completed;
    }

    pub fn cancel(&mut self) {
        self.status = NotificationJobStatus::Cancelled;
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct TimeOfDay {
    pub hours: u32,
    pub minutes: u32,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct RandomNotificationSettings {
    start: TimeOfDay,
    period_hours: u32,
    active: bool,
    snooze_limit: Option<u32>,
    snooze_duration: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct NotificationSettings {
    random: RandomNotificationSettings,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct UserSettings {
    notifications: NotificationSettings,
    pushTokens: Vec<String>,
    timezone: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct User {
    #[serde(rename = "_id")]
    _id: ObjectId,
    settings: UserSettings,
}
