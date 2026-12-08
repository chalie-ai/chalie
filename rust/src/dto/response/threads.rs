use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub turn_id: Option<i64>,
    pub last_activity_at: Option<String>,
    pub preview: String,
    pub row_count: i64,
    pub gist: Option<String>,
    #[serde(rename = "type")]
    pub type_: String,
    pub project_id: Option<i64>,
    pub unread: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TurnBlock {
    pub turn_id: i64,
    pub gist: Option<String>,
    pub preview: String,
    pub last_activity_at: Option<String>,
    pub working: bool,
    pub duration_ms: i64,
    pub messages: Vec<crate::dto::contract::message::Message>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub channel: Option<String>,
    pub crashed: bool,
    pub cancelled: bool,
    pub archived: bool,
    pub project_id: Option<i64>,
    pub unread: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadBatch {
    pub blocks: Vec<TurnBlock>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSettings {
    pub provider_id: Option<i64>,
    pub thinking_level: String,
    pub turn_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadArchive {
    pub turn_id: i64,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadRename {
    pub turn_id: i64,
    pub gist: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadProject {
    pub turn_id: i64,
    pub project_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadRead {
    pub turn_id: i64,
    pub unread: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TurnExecution {
    pub id: i64,
    pub channel: String,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub turn_id: i64,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub cancel_requested: bool,
    pub state: String,
    pub stop_reason: Option<String>,
    pub input_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TurnSendResult {
    pub queued: bool,
    pub thread_id: i64,
    pub execution: Option<TurnExecution>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueuedMessage {
    pub thread_id: i64,
    pub role: String,
    pub message: String,
    pub attachments: Vec<crate::dto::contract::attachment::Attachment>,
    pub time: String,
    pub reply_from: Option<crate::dto::contract::message::ReplyFrom>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadQueue {
    pub messages: Vec<QueuedMessage>,
}

/// v1 tip `api/response/threads.py:130-134`: the lane whose waiting message was
/// replaced, plus the new text.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadQueueEdit {
    pub turn_id: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TurnStopResult {
    pub cancelled: Option<bool>,
    pub reason: Option<String>,
}
