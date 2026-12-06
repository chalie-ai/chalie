//! v1: `backend/api/response/lists.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ListResponse {
    pub id: String,
    pub name: String,
    pub list_type: String,
    pub item_count: i64,
    pub checked_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListItemResponse {
    pub id: String,
    pub content: String,
    pub checked: bool,
    pub position: i64,
    pub added_at: String,
    pub updated_at: String,
}
