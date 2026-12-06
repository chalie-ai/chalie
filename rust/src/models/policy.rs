use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    Internal,
    Allow,
    Ask,
    Deny,
}

#[model(table = "policy")]
pub struct Policy {
    pub id: i64,
    pub channel: String,
    pub permission: String,
    pub setting: Setting,
}
