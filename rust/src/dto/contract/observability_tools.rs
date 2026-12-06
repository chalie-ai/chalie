//! v1: `backend/api/dto/observability_tools.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ToolUsage {
    pub tool_name: String,
    pub count: i64,
    pub last_used_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolUsageList {
    pub generated_at: String,
    pub tools: Vec<ToolUsage>,
}
