//! v1: `backend/api/dto/message.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Thinking {
    pub traces: Vec<String>,
    pub duration_ms: i64,
    pub tokens: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanTask {
    pub number: i64,
    pub title: String,
    pub task: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReplyFrom {
    pub tool_name: Option<String>,
    pub summary: Option<String>,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub id: String,
    pub role: String,
    pub content: String,
    pub timestamp: String,
    pub created_at: String,
    pub turn_id: Option<i64>,
    pub attachments: Option<Vec<crate::dto::contract::attachment::Attachment>>,
    pub tool_calls: Option<Vec<crate::dto::contract::chip::Chip>>,
    pub segments: Option<Vec<crate::dto::contract::segment::Segment>>,
    pub settled: Option<bool>,
    pub joined: Option<bool>,
    pub speaker: Option<String>,
    pub reply_from: Option<ReplyFrom>,
    pub voice_state: Option<String>,
    pub thinking: Option<Thinking>,
    pub plan: Option<Vec<PlanTask>>,
}
