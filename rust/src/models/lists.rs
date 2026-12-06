use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "lists")]
pub struct List {
    pub id: String,
    pub name: String,
    #[default]
    pub list_type: String,
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}
