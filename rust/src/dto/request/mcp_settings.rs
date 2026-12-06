//! v1: `backend/api/request/mcp_settings.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct McpSettingsUpdate {
    pub enabled: Option<bool>,
    #[validate(min_value(1024), max_value(65535))]
    pub port: Option<i64>,
}
