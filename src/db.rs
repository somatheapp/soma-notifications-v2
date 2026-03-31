use crate::models::{
    legacy::LegacyNotificationTimes, notification::Notification, study::Study, user::User,
};
use anyhow::{anyhow, Result};
use futures_util::{stream::StreamExt, TryStreamExt};
use mongodb::{
    bson::{self, doc, oid::ObjectId},
    options::{ClientOptions, ReplaceOneModel, ReturnDocument, WriteModel},
    Client, Database,
};

pub struct DatabaseContext {
    client: Client,
    database: Database,
}

impl DatabaseContext {
    pub async fn new(uri: &str) -> Result<Self> {
        let mut client_options = ClientOptions::parse(uri).await?;
        client_options.app_name = Some("notifications_v2".to_string());

        let client = Client::with_options(client_options.clone())?;

        match client.default_database() {
            Some(database) => Ok(Self { client, database }),
            None => Err(anyhow!(
                "Could not get default database from the connection string"
            )),
        }
    }

    /// Creates a DatabaseContext from existing client and database.
    /// This is intended for test infrastructure only.
    #[doc(hidden)]
    pub fn from_client_and_database(client: Client, database: Database) -> Self {
        Self { client, database }
    }

    /// Returns a reference to the underlying database.
    /// This is intended for test infrastructure only.
    #[doc(hidden)]
    pub fn database(&self) -> &Database {
        &self.database
    }
}

#[allow(async_fn_in_trait)]
pub trait UserStore {
    async fn find_many_unscheduled_users(
        &self,
        study_name: &str,
        expected_count: i64,
    ) -> Result<Vec<User>>;
    async fn find_user(&self, oid: &ObjectId) -> Result<Option<User>>;
}

impl UserStore for DatabaseContext {
    async fn find_user(&self, oid: &ObjectId) -> Result<Option<User>> {
        let users_collection = self.database.collection::<User>("users");
        Ok(users_collection.find_one(doc! { "_id": oid }).await?)
    }

    async fn find_many_unscheduled_users(
        &self,
        study_name: &str,
        expected_count: i64,
    ) -> Result<Vec<User>> {
        let users_collection = self.database.collection::<User>("users");
        let studies_collection = self.database.collection::<Study>("studies");

        let study = studies_collection
            .find_one(doc! { "name": study_name })
            .await?
            .ok_or_else(|| anyhow::anyhow!("Study '{study_name}' not found"))?;
        let study_id = study.id;

        // NOTE: This aggregation pipeline uses MongoDB fields that are NOT in the User struct:
        // - studyEnrollments: Array in MongoDB used for filtering (enrollDate, unenrollDate, study)
        // - These fields exist in MongoDB documents but are ignored during deserialization
        // - The filtering happens at the database level before documents reach Rust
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
                    "userLocalDate": {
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
                "$lookup": {
                    "from": "notifications",
                    "let": {
                        "u_id":"$_id",
                        "u_tz": "$settings.timezone",
                        "local_day": "$userLocalDate"
                    },
                    "pipeline": [
                        doc! {
                            "$match": {
                                "$expr": {
                                    "$and": [
                                        doc! { "$eq": ["$user", "$$u_id"] },
                                        doc! { "$eq": ["$localDate", "$$local_day"] },
                                        doc! { "$eq": ["$status", "pending"] },
                                        doc! { "$eq": ["$timezoneWhenScheduled", "$$u_tz"] }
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
                "$match": {
                    "$expr": {
                        "$lt": [{ "$size": "$current_jobs" }, expected_count]
                    }
                }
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
    async fn find_one_notification(&self, oid: &ObjectId) -> Result<Option<Notification>>;
    async fn find_one_pending_notification(&self) -> Result<Option<Notification>>;
    async fn find_many_notifications_by_user(&self, user: &User) -> Result<Vec<Notification>>;
    async fn update_one_notification(&self, notification: &Notification) -> Result<()>;
    async fn update_many_notifications(&self, notifications: Vec<Notification>) -> Result<()>;
    async fn insert_many_notifications(&self, notifications: Vec<Notification>) -> Result<()>;
}

impl NotificationStore for DatabaseContext {
    async fn find_one_notification(&self, oid: &ObjectId) -> Result<Option<Notification>> {
        let notifications_collection = self.database.collection::<Notification>("notifications");
        let result = notifications_collection
            .find_one(doc! { "_id": oid })
            .await?;
        Ok(result)
    }

    async fn find_one_pending_notification(&self) -> Result<Option<Notification>> {
        let notifications_collection = self.database.collection::<Notification>("notifications");

        let result = notifications_collection
            .find_one_and_update(
                doc! {
                    "$or": [
                        {
                            "status": "pending",
                            "$expr": { "$lte": ["$scheduledTime", "$$NOW"] }
                        },
                        {
                            "status": "in-flight",
                            "$expr": {
                                "$lt": [
                                    "$leaseTime",
                                    {
                                        "$dateSubtract": {
                                            "startDate": "$$NOW",
                                            "unit": "minute",
                                            "amount": 5
                                        }
                                    }
                                ]
                            }
                        }
                    ]
                },
                vec![doc! {
                    "$set": {
                        "status": "in-flight",
                        "leaseTime": "$$NOW",
                    }
                }],
            )
            .return_document(ReturnDocument::After)
            .await;

        tracing::debug!("found notification {:?}", result);

        match result {
            Ok(Some(n)) => Ok(Some(n)),
            Ok(None) => {
                tracing::warn!("MongoDB returned None: No document matched the filter.");
                Ok(None)
            }
            Err(e) => {
                // THIS is where your "invisible" error is hiding.
                tracing::error!("THE ACTUAL ERROR: {:?}", e);
                Err(e.into())
            }
        }

        // if let Some(doc) = result {
        //     let notification: Notification = mongodb::bson::from_document(doc).map_err(|e| {
        //         tracing::error!("Deserialization failed: {}", e);
        //         e
        //     })?;
        //     Ok(Some(notification))
        // } else {
        //     Ok(None)
        // }
    }

    async fn find_many_notifications_by_user(&self, user: &User) -> Result<Vec<Notification>> {
        let notifications_collection = self.database.collection::<Notification>("notifications");
        let cursor = notifications_collection
            .find(doc! { "user": user.id() })
            .await?;
        let notifications: Vec<Notification> = cursor.try_collect().await?;
        Ok(notifications)
    }

    async fn update_one_notification(&self, notification: &Notification) -> Result<()> {
        let notification_id = notification
            .id
            .ok_or_else(|| anyhow::anyhow!("notification id is required for update"))?;
        let notifications_collection = self.database.collection::<Notification>("notifications");
        notifications_collection
            .replace_one(doc! { "_id": notification_id }, notification)
            .await?;
        Ok(())
    }

    async fn update_many_notifications(&self, notifications: Vec<Notification>) -> Result<()> {
        let notifications_collection = self.database.collection::<Notification>("notifications");
        let namespace = notifications_collection.namespace();

        let models: Vec<WriteModel> = notifications
            .into_iter()
            .map(|n| -> Result<WriteModel> {
                let notification_id =
                    n.id.ok_or_else(|| anyhow::anyhow!("notification id is required for update"))?;
                let filter = doc! { "_id": notification_id };
                let replacement = bson::to_document(&n)?;

                let model = ReplaceOneModel::builder()
                    .namespace(namespace.clone())
                    .filter(filter)
                    .replacement(replacement)
                    .build();

                Ok(WriteModel::ReplaceOne(model))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        if !models.is_empty() {
            self.client.bulk_write(models).await?;
        }

        Ok(())
    }

    async fn insert_many_notifications(&self, notifications: Vec<Notification>) -> Result<()> {
        let notifications_collection = self.database.collection::<Notification>("notifications");
        notifications_collection.insert_many(notifications).await?;
        Ok(())
    }
}

#[allow(async_fn_in_trait)]
pub trait LegacyNotificationTimesStore {
    async fn insert_one_legacy_notification_times(
        &self,
        legacy_notification_times: &LegacyNotificationTimes,
    ) -> Result<()>;
}

impl LegacyNotificationTimesStore for DatabaseContext {
    async fn insert_one_legacy_notification_times(
        &self,
        legacy_notification_times: &LegacyNotificationTimes,
    ) -> Result<()> {
        let legacy_notification_times_collection = self
            .database
            .collection::<LegacyNotificationTimes>("notification_times");
        legacy_notification_times_collection
            .insert_one(legacy_notification_times)
            .await?;
        Ok(())
    }
}
