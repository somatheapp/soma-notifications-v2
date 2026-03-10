use crate::models::{Notification, Study, User};
use anyhow::Result;
use futures_util::stream::StreamExt;
use mongodb::{
    bson::{doc, oid::ObjectId},
    options::ClientOptions,
    Client, Database,
};
use std::env;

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

#[allow(async_fn_in_trait)]
pub trait UserStore {
    async fn find_users_needing_schedule(
        &self,
        study_name: &str,
        expected_count: i64,
    ) -> Result<Vec<User>>;
}

impl UserStore for DatabaseContext {
    async fn find_users_needing_schedule(
        &self,
        study_name: &str,
        expected_count: i64,
    ) -> Result<Vec<User>> {
        let users_collection = self.database.collection::<User>("users");
        let studies_collection = self.database.collection::<Study>("studies");

        let study = studies_collection
            .find_one(doc! { "name": study_name })
            .await?
            .ok_or_else(|| anyhow::anyhow!("Study '{}' not found", study_name))?;
        let study_id = study.id();

        let pipeline = [
            // 1. Flatten study enrollments so elements instead of an array
            doc! {
                "$unwind": "$studyEnrollments"
            },
            // 2. Find all users that are currently active
            doc! {
                "$match": {
                    "studyEnrollments.study": study_id,
                    "studyEnrollments.unenrollDate": { "$exists": false },
                    "$expr": {
                        "$lte": [
                            {
                                "$dateDiff": {
                                    "startDate": "$studyEnrollments.enrollDate",
                                    "endDate": "$$NOW",
                                    "unit": "day"
                                }
                            },
                            120
                        ]
                    }
                }
            },
            // 2. Figure out what today is for the user
            doc! {
                "$addFields": {
                    "user_local_date": {
                        "$dateToString": {
                            "date": "$$NOW",
                            "timezone": "$settings.timezone",
                            "format": "%Y-%m-%d"
                        }
                    }
                }
            },
            // 3. Find all notifications for the current day
            doc! {
                "lookup": {
                    "from": "notifications",
                    "let": {
                        "u_id":"$_id",
                        "u_tz": "$settings.timezone",
                        "local_day": "$user_local_date"
                    },
                    "pipeline": [
                        doc! {
                            "$match": {
                                "$expr": {
                                    "$and": [
                                        doc! { "$eq": ["$user", "$$u_id"] },
                                        doc! { "$eq": ["$localDate", "$$local_day"] },
                                        doc! { "$eq": ["$status", "pending"] },
                                        doc! { "$eq": ["$timezone", "$$u_tz"] }
                                    ]
                                }
                            }
                        }
                    ],
                    "as": "current_jobs"
                }
            },
            // 4. Match all users that don't have the right amount of notifications
            doc! {
                "$match": {"current_jobs": { "$size": { "$lt": expected_count } } }
            },
            // 5. Un-unwind documents to get rid of duplicate user documents
            doc! {
                "$group": {
                    "_id": "$_id",
                    "root": { "$first": "$$ROOT" },
                }
            },
            doc! { "$replaceRoot": { "newRoot": "$root"} },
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

#[allow(async_fn_in_trait)]
pub trait NotificationStore {
    async fn cancel_mismatched_jobs(&self, user_id: ObjectId, correct_tz: &str) -> Result<()>;
    async fn bulk_insert_jobs(&self, notifications: Vec<Notification>) -> Result<()>;
}

impl NotificationStore for DatabaseContext {
    async fn cancel_mismatched_jobs(&self, user_id: ObjectId, correct_tz: &str) -> Result<()> {
        let notifications_collection = self.database.collection::<Notification>("notifications");

        let filter = doc! {
            "$match": {
                "user": { "$eq": user_id },
                "timezone_when_scheduled": { "$neq": correct_tz }
            }
        };
        let update = doc! { "$set": { "status": "cancelled" } };

        notifications_collection.update_many(filter, update).await?;

        Ok(())
    }
    async fn bulk_insert_jobs(&self, notifications: Vec<Notification>) -> Result<()> {
        let notifications_collection = self.database.collection::<Notification>("notifications");

        notifications_collection.insert_many(notifications).await?;

        Ok(())
    }
}
