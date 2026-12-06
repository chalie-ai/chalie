use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "mcp_client_servers")]
pub struct McpClientServer {
    pub id: String,
    pub name: String,
    pub host: String,
    #[default]
    pub headers: db::Json<BTreeMap<String, String>>,
    #[default]
    pub enabled: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
