//! v1: `backend/api/request/mcp_server.py` — pass 1B shape only, no behaviour.

use serde_json::Value;

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct McpServerRequest {
    #[validate(min_length(1), max_length(200))]
    pub name: Option<String>,
    #[validate(min_length(1))]
    pub host: Option<String>,
    pub headers: Option<Value>,
    pub enabled: Option<bool>,
}
