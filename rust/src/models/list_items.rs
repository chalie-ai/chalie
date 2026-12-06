use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "list_items")]
pub struct ListItem {
    pub id: String,
    pub list_id: String,
    pub content: String,
    #[default]
    pub checked: bool,
    #[default]
    pub position: i64,
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    #[default]
    pub added_at: Timestamp,
    pub updated_at: Timestamp,
    pub removed_at: Option<Timestamp>,
}
