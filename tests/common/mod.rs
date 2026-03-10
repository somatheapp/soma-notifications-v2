use mongodb::Client;
use notifications_v2::{db::DatabaseContext, models::User};
use serde_json::json;

pub async fn setup_clean_database() -> DatabaseContext {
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
    let user: User = serde_json::from_value(json!({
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
    }))
    .unwrap();

    seed_users(&ctx, &user).await;

    ctx
}

pub async fn seed_users(_ctx: &DatabaseContext, _user: &User) {}
