use anyhow::Result;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

/**
 * NOTE(@broar): The nested structure is super easy to do in JS, but doing
 *   it in rust is a different story. Had I used rust from the start I would
 *   have made my db structure more flat. Here's a Typescript example of what
 *   this should be (in case you struggle with the nested serde structs)
 *
 *   {
 *     id: ObjectId,
 *     settings: {
 *       pushTokens: str[],
 *       timezone: str,
 *       notifications: {
 *         random: {
 *           start: { hours: int, minutes: int },
 *           period_hours: int,
 *           snooze_limit?: int,
 *           snooze_duration?: int
 *         }
 *       }
 *     }
 *   }
 */

#[derive(Serialize, Deserialize, Debug)]
pub struct TimeOfDay {
    pub hours: u32,
    pub minutes: u32,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RandomNotificationSettings {
    start: TimeOfDay,
    period_hours: u32,
    active: bool,
    snooze_limit: Option<u32>,
    snooze_duration: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    random: RandomNotificationSettings,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UserSettings {
    notifications: NotificationSettings,
    push_tokens: Vec<String>,
    timezone: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StudyEnrollment {
    pub study: ObjectId,
    pub enroll_date: DateTime<Utc>,
    pub unenroll_date: Option<DateTime<Utc>>,
    pub app_id: ObjectId,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct User {
    #[serde(rename = "_id")]
    id: ObjectId,
    settings: UserSettings,

    // --- Fields added by MongoDB aggregation ---
    #[serde(with = "local_date_format")]
    user_local_date: NaiveDate,

    // --- Fields useful for testing ---
    // NOTE(@broarr): This is not a vector because the aggregate pipeline unwinds
    //   the `studyEnrollments` field when looking things up. I'd have to add an
    //   additional aggregation step to recombine everything if this were a Vec.
    //   Since this is only used in test, I don't care about the shape too much
    //
    //   This is marked optional as another testing crutch. I want study enrollments
    //   to test the aggregate pipeline, but I don't want to clutter the production
    //   code with the `Default` implementation of a struct that doesn't matter
    #[cfg_attr(test, serde(default))]
    study_enrollments: Option<StudyEnrollment>,
}

mod local_date_format {
    use chrono::NaiveDate;
    use serde::{self, Deserialize, Deserializer, Serializer};

    const FORMAT: &str = "%Y-%m-%d";

    pub fn serialize<S>(date: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let s = format!("{}", date.format(FORMAT));
        serializer.serialize_str(&s)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<NaiveDate, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        NaiveDate::parse_from_str(&s, FORMAT).map_err(serde::de::Error::custom)
    }
}

impl User {
    pub fn id(&self) -> ObjectId {
        self.id
    }

    pub fn timezone(&self) -> &str {
        &self.settings.timezone
    }

    pub fn start_time(&self) -> Result<NaiveTime> {
        let TimeOfDay { hours, minutes } = self.settings.notifications.random.start;
        let time = format!("{}:{}", hours, minutes);
        let parsed_time = NaiveTime::parse_from_str(&time, "%h:%m")?;

        Ok(parsed_time)
    }

    pub fn end_time(&self) -> Result<NaiveTime> {
        let start_time = self.start_time()?;
        let period_end = self.settings.notifications.random.period_hours;

        Ok(start_time + Duration::minutes(i64::from(period_end)))
    }

    pub fn window(&self) -> Duration {
        let RandomNotificationSettings {
            snooze_limit,
            snooze_duration,
            ..
        } = self.settings.notifications.random;

        let window =
            if let (Some(snooze_limit), Some(snooze_duration)) = (snooze_limit, snooze_duration) {
                snooze_limit * snooze_duration
            } else {
                60
            };

        Duration::minutes(i64::from(window))
    }

    pub fn step(&self) -> Duration {
        let RandomNotificationSettings {
            snooze_duration, ..
        } = self.settings.notifications.random;

        if let Some(step) = snooze_duration {
            Duration::minutes(i64::from(step))
        } else {
            Duration::minutes(10)
        }
    }

    pub fn local_date(&self) -> NaiveDate {
        self.user_local_date
    }

    pub fn push_tokens(&self) -> Vec<String> {
        self.settings.push_tokens.clone()
    }
}
