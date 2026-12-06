//! v1: `backend/api/response/mcp_tool.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct McpTool {
    pub tool_name: String,
    pub summary: String,
    #[serde(rename = "schema")]
    pub schema_: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoverableTools {
    pub tools: Vec<String>,
    pub count: i64,
}
