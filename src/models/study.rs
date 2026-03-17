use mongodb::bson::oid::ObjectId;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    #[serde(rename = "_id")]
    pub id: ObjectId,
    pub name: String,
}
