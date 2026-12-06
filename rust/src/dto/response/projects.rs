use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ProjectResponse {
    pub id: i64,
    pub name: String,
    pub colour: String,
}
