use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use mongodb::{bson::oid::ObjectId, Client};
use notifications_v2::{db::DatabaseContext, scheduler::clock::Clock};

pub struct SeedStudies {
    pub active: ObjectId,
    pub inactive: ObjectId,
}

pub struct SeedUsers {
    pub active: ObjectId,
    pub inactive: ObjectId,
    pub aged_out: ObjectId,
}

pub async fn setup_clean_database<C: Clock>(
    clock: &C,
) -> Result<(DatabaseContext, SeedStudies, SeedUsers)> {
    let uri = std::env::var("MONGODB_URI").unwrap_or("mongodb://localhost:27017".into());
    let client = Client::with_uri_str(uri).await.unwrap();

    let db_name = format!("test_db_{}", uuid::Uuid::new_v4());
    let database = client.database(&db_name);

    database
        .collection::<mongodb::bson::Document>("users")
        .drop()
        .await
        .unwrap();
    database
        .collection::<mongodb::bson::Document>("jobs")
        .drop()
        .await
        .unwrap();

    let ctx = DatabaseContext::from_client_and_database(client, database);

    let studies = seed_studies(&ctx).await?;
    let users = seed_users(&ctx, &studies, clock).await?;

    Ok((ctx, studies, users))
}

pub async fn seed_notifications(
    ctx: &DatabaseContext,
    user_id: ObjectId,
    scheduled_times: Vec<DateTime<Utc>>,
    local_date: &str,
    timezone: &str,
    status: Option<&str>,
) -> Result<Vec<ObjectId>> {
    use chrono::NaiveDate;
    use notifications_v2::models::notification::{Notification, NotificationStatus};

    let notifications_collection = ctx.database().collection::<Notification>("notifications");
    let mut inserted_ids = Vec::new();

    let status_enum = match status.unwrap_or("pending") {
        "pending" => NotificationStatus::Pending,
        "sent" => NotificationStatus::Sent,
        "failed" => NotificationStatus::Failed,
        "canceled" => NotificationStatus::Canceled,
        "partial-failure" => NotificationStatus::PartialFailure,
        "in-flight" => NotificationStatus::InFlight,
        "completed" => NotificationStatus::Completed,
        _ => NotificationStatus::Pending,
    };

    let naive_date =
        NaiveDate::parse_from_str(local_date, "%Y-%m-%d").expect("Invalid date format");

    for scheduled_time in scheduled_times {
        let notification = Notification {
            id: None,
            user: user_id,
            scheduled_time,
            lease_time: None,
            local_date: naive_date,
            timezone_when_scheduled: timezone.to_string(),
            status: status_enum,
            receipt_ids: vec![],
        };

        let result = notifications_collection.insert_one(&notification).await?;
        inserted_ids.push(result.inserted_id.as_object_id().unwrap());
    }

    Ok(inserted_ids)
}

pub async fn get_notifications(
    db: &mongodb::Database,
    user_id: ObjectId,
) -> Result<Vec<mongodb::bson::Document>> {
    let notifications_collection = db.collection::<mongodb::bson::Document>("notifications");
    let result: Vec<mongodb::bson::Document> = notifications_collection
        .find(mongodb::bson::doc! { "user": user_id })
        .await?
        .try_collect()
        .await?;
    Ok(result)
}

pub struct FixedClock {
    time: DateTime<Utc>,
}

impl FixedClock {
    pub fn new(time: DateTime<Utc>) -> Self {
        Self { time }
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.time
    }
}

pub fn current_local_date_for_timezone(tz_str: &str) -> String {
    use chrono_tz::Tz;
    let now = chrono::Utc::now();
    let tz: Tz = tz_str.parse().expect("Invalid timezone string");
    now.with_timezone(&tz).format("%Y-%m-%d").to_string()
}

pub fn local_date_for_timezone_with_offset(tz_str: &str, days_offset: i64) -> String {
    use chrono_tz::Tz;
    let now = chrono::Utc::now();
    let tz: Tz = tz_str.parse().expect("Invalid timezone string");
    let local = now.with_timezone(&tz) + chrono::Duration::days(days_offset);
    local.format("%Y-%m-%d").to_string()
}

pub async fn update_user_timezone(
    ctx: &DatabaseContext,
    user_id: ObjectId,
    new_timezone: &str,
) -> Result<()> {
    use mongodb::bson::doc;

    ctx.database()
        .collection::<mongodb::bson::Document>("users")
        .update_one(
            doc! { "_id": user_id },
            doc! { "$set": { "settings.timezone": new_timezone } },
        )
        .await?;

    Ok(())
}

async fn seed_studies(ctx: &DatabaseContext) -> Result<SeedStudies> {
    use mongodb::bson::doc;

    let active_study_id = ObjectId::parse_str("5a0000000000000000000001").unwrap();
    let inactive_study_id = ObjectId::parse_str("5b0000000000000000000001").unwrap();

    let studies_collection = ctx.database().collection("studies");

    studies_collection
        .insert_one(doc! {
            "_id": active_study_id,
            "name": "Active Study"
        })
        .await?;

    studies_collection
        .insert_one(doc! {
            "_id": inactive_study_id,
            "name": "Inactive Study"
        })
        .await?;

    Ok(SeedStudies {
        active: active_study_id,
        inactive: inactive_study_id,
    })
}

async fn seed_users<C: Clock>(
    ctx: &DatabaseContext,
    studies: &SeedStudies,
    clock: &C,
) -> Result<SeedUsers> {
    let users_collection = ctx.database().collection("users");

    let active_id = ObjectId::parse_str("000000000000000000000001").unwrap();
    let active_user = UserBuilder::new(1)
        .timezone("America/New_York")
        .enrolled_in(studies.active)
        .enrolled_days_ago(84)
        .base_date(clock.now())
        .build();

    let inactive_id = ObjectId::parse_str("000000000000000000000002").unwrap();
    let inactive_user = UserBuilder::new(2)
        .timezone("America/Los_Angeles")
        .enrolled_in(studies.inactive)
        .enrolled_days_ago(84)
        .base_date(clock.now())
        .build();

    let aged_out_id = ObjectId::parse_str("000000000000000000000003").unwrap();
    let aged_out_user = UserBuilder::new(3)
        .timezone("America/New_York")
        .enrolled_in(studies.active)
        .enrolled_days_ago(176)
        .base_date(clock.now())
        .build();

    users_collection
        .insert_many(vec![active_user, inactive_user, aged_out_user])
        .await?;

    Ok(SeedUsers {
        active: active_id,
        inactive: inactive_id,
        aged_out: aged_out_id,
    })
}

struct UserBuilder {
    id: ObjectId,
    timezone: String,
    push_tokens: Vec<String>,
    enroll_study: ObjectId,
    enroll_days_ago: i64,
    window_start_hour: u32,
    window_period_hours: u32,
    notifications_active: bool,
    base_date: DateTime<Utc>,
}

impl UserBuilder {
    fn new(id_suffix: u32) -> Self {
        let id = ObjectId::parse_str(format!("00000000000000000000000{:01}", id_suffix))
            .expect("Valid ObjectId format");

        Self {
            id,
            timezone: "America/New_York".to_string(),
            push_tokens: vec![format!("push-token-{}", id_suffix)],
            enroll_study: ObjectId::new(),
            enroll_days_ago: 84,
            window_start_hour: 9,
            window_period_hours: 8,
            notifications_active: true,
            base_date: Utc::now(),
        }
    }

    fn timezone(mut self, tz: &str) -> Self {
        self.timezone = tz.to_string();
        self
    }

    fn enrolled_in(mut self, study_id: ObjectId) -> Self {
        self.enroll_study = study_id;
        self
    }

    fn enrolled_days_ago(mut self, days: i64) -> Self {
        self.enroll_days_ago = days;
        self
    }

    fn base_date(mut self, now: DateTime<Utc>) -> Self {
        self.base_date = now;
        self
    }

    fn build(self) -> mongodb::bson::Document {
        use chrono_tz::Tz;
        use mongodb::bson::{doc, DateTime as BsonDateTime};

        let now = chrono::Utc::now();
        let enroll_date = now - chrono::Duration::days(self.enroll_days_ago);
        let enroll_date_bson = BsonDateTime::from_millis(enroll_date.timestamp_millis());

        let tz: Tz = self.timezone.parse().expect("Invalid timezone");
        let user_local_date = self
            .base_date
            .with_timezone(&tz)
            .format("%Y-%m-%d")
            .to_string();

        doc! {
            "_id": self.id,
            "settings": {
                "pushTokens": self.push_tokens,
                "timezone": self.timezone,
                "notifications": {
                    "random": {
                        "start": { "hours": self.window_start_hour as i32, "minutes": 0 },
                        "periodHours": self.window_period_hours as i32,
                        "active": self.notifications_active,
                        "snoozeDuration": 600,
                        "snoozeLimit": 6
                    }
                }
            },
            "userLocalDate": user_local_date,
            "studyEnrollments": [{
                "study": self.enroll_study,
                "enrollDate": enroll_date_bson,
            }]
        }
    }
}
