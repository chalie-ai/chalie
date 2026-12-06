use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "tool_configs")]
pub struct ToolConfig {
    pub id: String,
    pub tool_name: String,
    pub config_key: String,
    pub config_value: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
