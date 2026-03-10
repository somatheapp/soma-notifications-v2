use anyhow::Result;
use mongodb::Client;
use notifications_v2::{db::DatabaseContext, models::User};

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
macro_rules! user {
    ($($json:tt)+) => {{
        let json_value = serde_json::json!($($json)+);
        let user: User = serde_json::from_value(json_value)
            .expect("Failed to deserialize User from macro input");
        user
    }};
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
            }
        }),
        user!({
            "id": "testing2",
            "settings": {
                "push_tokens": ["push-2"],
                "timezone": "America/New_York",
                "notifications": {
                    "random": {
                        "start": { "hours": 8, "minutes": 00 },
                        "period_hours": 8,
                        "snooze_duration": 10,
                        "snooze_limit": 6
                    }
                }
            }
        }),
    ];

    let users_collection = ctx.database.collection::<User>("users");
    users_collection.insert_many(users).await?;

    Ok(())
}
