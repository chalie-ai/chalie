//! v1: `backend/api/response/tool_calls.py` — pass 1B shape only, no behaviour.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolCallDetail {
    pub id: i64,
    pub tool_name: String,
    pub params: Value,
    pub result: Option<String>,
    pub summary: String,
    pub state: String,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub delegate: Option<crate::dto::contract::chip::DelegateRef>,
    pub pages: Vec<Page>,
}
