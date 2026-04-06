use crate::models::{
    legacy::LegacyNotificationTimes, notification::Notification, user::User,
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
    async fn find_many_unscheduled_users(&self, expected_count: i64) -> Result<Vec<User>>;
    async fn find_user(&self, oid: &ObjectId) -> Result<Option<User>>;
}

impl UserStore for DatabaseContext {
    async fn find_user(&self, oid: &ObjectId) -> Result<Option<User>> {
        let users_collection = self.database.collection::<User>("users");
        Ok(users_collection.find_one(doc! { "_id": oid }).await?)
    }

    async fn find_many_unscheduled_users(&self, expected_count: i64) -> Result<Vec<User>> {
        let users_collection = self.database.collection::<User>("users");

        let pipeline = [
            // 0. Skip users that can't be scheduled: no timezone means we can't compute a
            //    schedule, no push tokens means we can't deliver notifications.
            doc! {
                "$match": {
                    "settings.timezone": { "$exists": true, "$ne": "" },
                    "settings.pushTokens": { "$exists": true, "$not": { "$size": 0 } }
                }
            },
            // 1. Figure out what today is for the user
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
            // 2. Find all notifications for the current day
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
            // 3. Match all users that don't have the right amount of notifications
            doc! {
                "$match": {
                    "$expr": {
                        "$lt": [{ "$size": "$current_jobs" }, expected_count]
                    }
                }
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
        let notifications_collection = self
            .database
            .collection::<mongodb::bson::Document>("notifications");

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
            .await?;

        tracing::debug!("found notification {:?}", result);

        if let Some(doc) = result {
            let notification: Notification = mongodb::bson::from_document(doc).map_err(|e| {
                tracing::error!("Deserialization failed: {}", e);
                e
            })?;
            Ok(Some(notification))
        } else {
            Ok(None)
        }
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
