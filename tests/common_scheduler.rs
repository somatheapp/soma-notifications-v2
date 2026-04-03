use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use mongodb::{bson::oid::ObjectId, Client};
use notifications_v2::{db::DatabaseContext, scheduler::clock::Clock};

pub struct SeedUsers {
    pub active: ObjectId,
}

pub async fn setup_clean_database<C: Clock>(
    clock: &C,
) -> Result<(DatabaseContext, SeedUsers)> {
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

    let users = seed_users(&ctx, clock).await?;

    Ok((ctx, users))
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

async fn seed_users<C: Clock>(ctx: &DatabaseContext, clock: &C) -> Result<SeedUsers> {
    let users_collection = ctx.database().collection("users");

    let active_id = ObjectId::parse_str("000000000000000000000001").unwrap();
    let active_user = UserBuilder::new(1)
        .timezone("America/New_York")
        .base_date(clock.now())
        .build();

    users_collection.insert_one(active_user).await?;

    Ok(SeedUsers { active: active_id })
}

struct UserBuilder {
    id: ObjectId,
    timezone: String,
    push_tokens: Vec<String>,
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

    fn base_date(mut self, now: DateTime<Utc>) -> Self {
        self.base_date = now;
        self
    }

    fn build(self) -> mongodb::bson::Document {
        use chrono_tz::Tz;
        use mongodb::bson::doc;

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
        }
    }
}
