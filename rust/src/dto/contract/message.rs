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

/// One conversation row — v1 tip `api/dto/message.py:35-53` `Message`.
///
/// No thread id on the row: v1 `262279a8` dropped it ("thread messages no longer
/// repeat the thread id on every row"). A message is reached through the turn it
/// belongs to, never the other way round.
#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub id: String,
    pub role: String,
    pub content: String,
    pub timestamp: String,
    pub created_at: String,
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
