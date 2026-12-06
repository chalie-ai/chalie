//! v1: `backend/api/response/mcp_server.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct McpServer {
    pub id: String,
    pub name: String,
    pub host: String,
    pub enabled: bool,
    pub connected: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpTestResult {
    pub connected: bool,
    pub tool_count: i64,
    pub error: Option<String>,
}
