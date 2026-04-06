use anyhow::Result;
use chrono::{Duration, NaiveDate, NaiveTime};
use chrono_tz::Tz;
use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use validator::Validate;

/**
 * NOTE(@broar): The nested structure is super easy to do in JS, but doing
 *   it in rust is a different story. Had I used rust from the start I would
 *   have made my db structure more flat. Here's a Typescript example of what
 *   this should be (in case you struggle with the nested serde structs)
 *
 *   {
 *     id: `ObjectId`,
 *     settings: {
 *       pushTokens: str[],
 *       timezone: str,
 *       notifications: {
 *         random: {
 *           start: { hours: int, minutes: int },
 *           `period_hours`: int,
 *           `snooze_limit?`: int,
 *           `snooze_duration?`: int
 *         }
 *       }
 *     }
 *   }
 */

#[derive(Serialize, Deserialize, Debug, Validate)]
pub struct TimeOfDay {
    #[validate(range(min = 0, max = 23))]
    pub hours: u32,
    #[validate(range(min = 0, max = 59))]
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
    #[serde(default)]
    push_tokens: Vec<String>,
    timezone: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct User {
    #[serde(rename = "_id")]
    id: ObjectId,
    settings: UserSettings,

    // --- Fields added by MongoDB aggregation ---
    #[serde(with = "local_date_format", default)]
    user_local_date: Option<NaiveDate>,
}

mod local_date_format {
    use chrono::NaiveDate;
    use serde::{self, Deserialize, Deserializer, Serializer};

    const FORMAT: &str = "%Y-%m-%d";

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S>(date: &Option<NaiveDate>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match date {
            Some(d) => {
                let s = format!("{}", d.format(FORMAT));
                serializer.serialize_str(&s)
            }
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<NaiveDate>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s: Option<String> = Option::deserialize(deserializer)?;
        match s {
            Some(s) => NaiveDate::parse_from_str(&s, FORMAT)
                .map(Some)
                .map_err(serde::de::Error::custom),
            None => Ok(None),
        }
    }
}

impl User {
    pub fn id(&self) -> ObjectId {
        self.id
    }

    pub fn timezone(&self) -> &str {
        &self.settings.timezone
    }

    pub fn validate_timezone(&self) -> Result<()> {
        let _: Tz = self.settings.timezone.parse()?;
        Ok(())
    }

    pub fn start_time(&self) -> Result<NaiveTime> {
        let TimeOfDay { hours, minutes } = self.settings.notifications.random.start;
        NaiveTime::from_hms_opt(hours, minutes, 0)
            .ok_or_else(|| anyhow::anyhow!("Invalid time: {hours}:{minutes}"))
    }

    pub fn end_time(&self) -> Result<NaiveTime> {
        let TimeOfDay { hours, minutes } = self.settings.notifications.random.start;
        let period_end = self.settings.notifications.random.period_hours;
        let start_time = NaiveTime::from_hms_opt(hours, minutes, 0)
            .ok_or_else(|| anyhow::anyhow!("Invalid time: {hours}:{minutes}"))?;

        Ok(start_time + Duration::hours(i64::from(period_end)))
    }

    pub fn period(&self) -> Duration {
        Duration::hours(i64::from(self.settings.notifications.random.period_hours))
    }

    pub fn window(&self) -> Duration {
        let RandomNotificationSettings {
            snooze_limit,
            snooze_duration,
            ..
        } = self.settings.notifications.random;

        if let (Some(limit), Some(dur_secs)) = (snooze_limit, snooze_duration) {
            // Multiply limit by duration in seconds
            Duration::seconds(i64::from(limit * dur_secs))
        } else {
            Duration::minutes(60)
        }
    }

    pub fn step(&self) -> Duration {
        let RandomNotificationSettings {
            snooze_duration, ..
        } = self.settings.notifications.random;

        if let Some(step) = snooze_duration {
            Duration::seconds(i64::from(step))
        } else {
            Duration::minutes(10)
        }
    }

    pub fn local_date(&self) -> Option<NaiveDate> {
        self.user_local_date
    }

    pub fn push_tokens(&self) -> &[String] {
        &self.settings.push_tokens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn create_test_user(period_hours: u32) -> User {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "pushTokens": [],
                "timezone": "UTC",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 0 },
                        "periodHours": period_hours,
                        "active": true
                    }
                }
            },
            "userLocalDate": "2026-01-01"
        });

        serde_json::from_value(json_value).expect("Failed to create test user")
    }

    fn create_test_user_with_start(hours: u32, minutes: u32, period_hours: u32) -> User {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "pushTokens": [],
                "timezone": "UTC",
                "notifications": {
                    "random": {
                        "start": { "hours": hours, "minutes": minutes },
                        "periodHours": period_hours,
                        "active": true
                    }
                }
            },
            "userLocalDate": "2026-01-01"
        });

        serde_json::from_value(json_value).expect("Failed to create test user")
    }

    fn create_test_user_with_timezone(timezone: &str) -> User {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "pushTokens": [],
                "timezone": timezone,
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 0 },
                        "periodHours": 8,
                        "active": true
                    }
                }
            },
            "userLocalDate": "2026-01-01"
        });

        serde_json::from_value(json_value).expect("Failed to create test user")
    }

    #[test]
    fn test_end_time_uses_hours_not_minutes() {
        let user = create_test_user(8);

        let actual = user.end_time().unwrap();
        let expected = NaiveTime::from_hms_opt(16, 0, 0).unwrap();

        assert_eq!(actual, expected);
    }

    #[test]
    fn test_end_time_various_periods() {
        let test_cases = vec![(1, 9, 0), (4, 12, 0), (8, 16, 0), (12, 20, 0)];

        for (period_hours, expected_hour, expected_minute) in test_cases {
            let user = create_test_user(period_hours);
            let actual = user.end_time().unwrap();
            let expected = NaiveTime::from_hms_opt(expected_hour, expected_minute, 0).unwrap();

            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn test_start_time_invalid_hour() {
        let user = create_test_user_with_start(24, 0, 8);

        let result = user.start_time();

        assert!(result.is_err());
    }

    #[test]
    fn test_start_time_invalid_minute() {
        let user = create_test_user_with_start(8, 60, 8);

        let result = user.start_time();

        assert!(result.is_err());
    }

    #[test]
    fn test_validate_timezone_valid() {
        let user = create_test_user_with_timezone("America/New_York");

        let result = user.validate_timezone();

        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_timezone_invalid() {
        let user = create_test_user_with_timezone("Mars/Invalid");

        let result = user.validate_timezone();

        assert!(result.is_err());
    }

    fn create_user_with_date(date_str: &str) -> serde_json::Result<User> {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "pushTokens": [],
                "timezone": "UTC",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 0 },
                        "periodHours": 8,
                        "active": true
                    }
                }
            },
            "userLocalDate": date_str
        });

        serde_json::from_value(json_value)
    }

    #[test]
    fn test_local_date_format_serialize_normal_dates() {
        let test_cases = vec![
            ("2026-03-25", NaiveDate::from_ymd_opt(2026, 3, 25).unwrap()),
            ("2020-01-01", NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()),
            ("2030-12-31", NaiveDate::from_ymd_opt(2030, 12, 31).unwrap()),
            ("2025-06-15", NaiveDate::from_ymd_opt(2025, 6, 15).unwrap()),
        ];

        for (expected_str, date) in test_cases {
            let user = create_user_with_date(expected_str).unwrap();
            let serialized = serde_json::to_value(&user).unwrap();
            let actual = serialized["userLocalDate"].as_str().unwrap();

            assert_eq!(actual, expected_str);
            assert_eq!(user.local_date(), Some(date));
        }
    }

    #[test]
    fn test_local_date_format_deserialize_normal_dates() {
        let test_cases = vec![
            ("2026-03-25", NaiveDate::from_ymd_opt(2026, 3, 25).unwrap()),
            ("2020-01-01", NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()),
            ("2030-12-31", NaiveDate::from_ymd_opt(2030, 12, 31).unwrap()),
            ("2025-06-15", NaiveDate::from_ymd_opt(2025, 6, 15).unwrap()),
            ("2024-02-29", NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()),
        ];

        for (date_str, expected) in test_cases {
            let user = create_user_with_date(date_str).unwrap();
            let actual = user.local_date();

            assert_eq!(actual, Some(expected));
        }
    }

    #[test]
    fn test_local_date_format_deserialize_invalid_format() {
        let invalid_formats = vec![
            "03-25-2026", // MM-DD-YYYY
            "2026/03/25", // slashes instead of dashes
            "25-03-2026", // DD-MM-YYYY
        ];

        for invalid_format in invalid_formats {
            let result = create_user_with_date(invalid_format);
            assert!(result.is_err());
        }
    }

    #[test]
    fn test_local_date_format_deserialize_invalid_dates() {
        let invalid_dates = vec![
            "2026-02-30", // February 30th doesn't exist
            "2026-13-01", // Month 13 doesn't exist
            "2026-00-01", // Month 0 doesn't exist
            "2026-01-32", // January only has 31 days
            "2023-02-29", // 2023 is not a leap year
        ];

        for invalid_date in invalid_dates {
            let result = create_user_with_date(invalid_date);
            assert!(result.is_err());
        }
    }

    #[test]
    fn test_local_date_format_deserialize_garbage_input() {
        let garbage_inputs = vec!["not-a-date", "", "garbage", "2026-03-25extra", "12345"];

        for garbage in garbage_inputs {
            let result = create_user_with_date(garbage);
            assert!(result.is_err());
        }
    }

    #[test]
    fn test_local_date_format_round_trip() {
        let test_dates = vec![
            "2026-03-25",
            "2020-01-01",
            "2030-12-31",
            "2024-02-29",
            "2025-07-04",
            "2028-11-15",
        ];

        for date_str in test_dates {
            let user = create_user_with_date(date_str).unwrap();
            let serialized = serde_json::to_value(&user).unwrap();
            let deserialized: User = serde_json::from_value(serialized).unwrap();

            assert_eq!(user.local_date(), deserialized.local_date());
        }
    }

    #[test]
    fn test_local_date_format_leap_year() {
        let valid_leap = create_user_with_date("2024-02-29");
        assert!(valid_leap.is_ok());
        assert_eq!(
            valid_leap.unwrap().local_date(),
            Some(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap())
        );

        let invalid_leap = create_user_with_date("2023-02-29");
        assert!(invalid_leap.is_err());
    }

    fn create_user_without_push_tokens() -> serde_json::Result<User> {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "timezone": "UTC",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 0 },
                        "periodHours": 8,
                        "active": true
                    }
                }
            }
        });
        serde_json::from_value(json_value)
    }

    #[test]
    fn test_push_tokens_field_missing() {
        let user = create_user_without_push_tokens()
            .expect("Failed to deserialize user without pushTokens");
        assert_eq!(user.push_tokens(), &[] as &[String]);
    }

    #[test]
    fn test_push_tokens_field_empty() {
        let json_value = json!({
            "_id": ObjectId::new(),
            "settings": {
                "pushTokens": [],
                "timezone": "UTC",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 0 },
                        "periodHours": 8,
                        "active": true
                    }
                }
            }
        });
        let user: User = serde_json::from_value(json_value)
            .expect("Failed to deserialize user with empty pushTokens");
        assert_eq!(user.push_tokens(), &[] as &[String]);
    }
}
