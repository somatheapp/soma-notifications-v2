use crate::models::{NotificationJob, User};
use anyhow::Result;
use chrono::NaiveDate;
use futures_util::stream::StreamExt;
use mongodb::{
    bson::{doc, oid::ObjectId},
    options::ClientOptions,
    Client, Database,
};
use std::env;

#[allow(async_fn_in_trait)]
pub trait UserStore {
    async fn find_users_needing_schedule(
        &self,
        date: &NaiveDate,
        expected_count: i64,
    ) -> Result<Vec<User>>;
}

#[allow(async_fn_in_trait)]
pub trait NotificationJobStore {
    async fn cancel_and_insert_jobs(
        &self,
        user_id: &ObjectId,
        date: NaiveDate,
        new_jobs: Vec<NotificationJob>,
    ) -> Result<Vec<User>>;
}

pub struct DatabaseContext {
    pub client: Client,
    pub database: Database,
}

impl DatabaseContext {
    pub async fn init() -> Result<Self> {
        let uri = env::var("MONGODB_URI").unwrap_or_else(|_| "mongodb://localhost:27017".into());

        let mut client_options = ClientOptions::parse(uri).await?;
        client_options.app_name = Some("notifications_v2".to_string());

        let client = Client::with_options(client_options.clone())?;
        let database_name = client_options
            .default_database
            .clone()
            .unwrap_or_else(|| env::var("MONGODB_DB_NAME").unwrap_or_else(|_| "soma".to_string()));
        let database = client.database(&database_name);

        Ok(Self { client, database })
    }
}

impl UserStore for DatabaseContext {
    async fn find_users_needing_schedule(
        &self,
        date: &NaiveDate,
        expected_count: i64,
    ) -> Result<Vec<User>> {
        let users_collection = self.database.collection::<User>("users");
        let date = date.format("%Y-%m-%d").to_string();

        let pipeline = [
            doc! { "$match": { "active": true }},
            doc! {
                "lookup": {
                    "from": "notifications",
                    "let": { "u_id":"$_id", "u_tz":"$timezone"},
                    "pipeline": [
                        doc! {
                            "$match": {
                                "$expr": {
                                    "$and": [
                                        doc! { "$eq": ["$user", "$$u_id"]},
                                        doc! { "$eq": ["$localDate", date]},
                                        doc! { "$eq": ["$timezone", "$$u_tz"]},
                                        doc! { "$eq": ["$status", "pending"]},
                                    ]
                                }
                            }
                        }
                    ],
                    "as": "current_jobs"
                }
            },
            doc! {
                "$match": {"current_jobs": {"$size": expected_count}}
            },
        ];

        let mut cursor = users_collection.aggregate(pipeline).await?;
        let mut results = Vec::new();

        while let Some(doc) = cursor.next().await {
            let user: User = mongodb::bson::from_document(doc?)?;
            results.push(user);
        }

        Ok(results)
    }
}

impl NotificationJobStore for DatabaseContext {
    async fn cancel_and_insert_jobs(
        &self,
        user_id: &ObjectId,
        date: NaiveDate,
        new_jobs: Vec<NotificationJob>,
    ) -> Result<Vec<User>> {
        Ok(vec![])
    }
}
