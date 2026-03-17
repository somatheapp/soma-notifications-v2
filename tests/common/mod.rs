use anyhow::Result;
use mongodb::Client;
use notifications_v2::{
    db::DatabaseContext,
    models::{Notification, Study, User},
};

pub async fn setup_clean_database() -> Result<DatabaseContext> {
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

    let ctx = DatabaseContext { client, database };
    seed_users(&ctx).await?;

    Ok(ctx)
}

#[macro_export]
macro_rules! create {
    ($type:ty, $($json:tt)+) => {{
        let json_value = serde_json::json!($($json)+);
        let thing: $type = serde_json::from_value(json_value)
            .expect("Failed to deserialize ", stringify!($type), " from macro input");
        thing
    }};
}

#[macro_export]
macro_rules! study {
    ($($json:tt)+) => {{
        let json_value = serde_json::json!($($json)+);
        let study: Study = serde_json::from_value(json_value)
            .expect("Failed to deserialize Study from macro input");
        study
    }}
}

#[macro_export]
macro_rules! notification {
    ($($json:tt)+) => {{
        let json_value = serde_json::json!($($json)+);
        let notification: Notification = serde_json::from_value(json_value)
            .expect("Failed to deserialize Notification from macro input");
        notification
    }}
}

pub async fn seed_notifications(ctx: &DatabaseContext) -> Result<()> {
    let notifications: Vec<Notification> = vec![notification!({})];

    let notifications_collection = ctx.database.collection::<Notification>("notifications");
    notifications_collection.insert_many(notifications).await?;

    Ok(())
}

pub async fn seed_studies(ctx: &DatabaseContext) -> Result<()> {
    let studies: Vec<Study> = vec![study!({})];

    let studies_collection = ctx.database.collection::<Study>("studies");
    studies_collection.insert_many(studies).await?;

    Ok(())
}

pub async fn seed_users(ctx: &DatabaseContext) -> Result<()> {
    let users: Vec<User> = vec![
        user!({
            "id": "testing",
            "settings": {
                "push_tokens": ["push-1"],
                "timezone": "America/New_York",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 00 },
                        "period_hours": 8,
                        "snooze_duration": 10,
                        "snooze_limit": 6
                    }
                }
            },
            "study_enrollments": [
                {
                    "app_id": "X001",
                    "study": ObjectId,
                    "enroll_date": DateTime<Utc>,
                }
            ]
        }),
        user!({
            "id": "testing2",
            "settings": {
                "push_tokens": ["push-2"],
                "timezone": "America/New_York",
                "notifications": {
                    "random": {
                        "start": { "hours": 10, "minutes": 00 },
                        "period_hours": 8,
                        "snooze_duration": 10,
                        "snooze_limit": 6
                    }
                }
            },
        }),
    ];

    let users_collection = ctx.database.collection::<User>("users");
    users_collection.insert_many(users).await?;

    Ok(())
}
