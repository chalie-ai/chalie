use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PlanTaskStatus {
    Todo,
    InProgress,
    Done,
    Cancelled,
}

#[model(table = "plan_tasks")]
pub struct PlanTask {
    pub id: i64,
    pub transcript_id: i64,
    pub position: i64,
    pub title: String,
    pub task: String,
    #[default]
    pub status: PlanTaskStatus,
}
