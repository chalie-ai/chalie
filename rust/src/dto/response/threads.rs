use serde::Serialize;

/// The collapsed feed's row — v1 tip `api/response/threads.py:12-23`
/// `ThreadSummary`. Its key is `thread_id` at tip, not `turn_id` (v1 `262279a8`),
/// and it gained `context_size`.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub thread_id: Option<i64>,
    pub last_activity_at: Option<String>,
    pub preview: String,
    pub row_count: i64,
    pub gist: Option<String>,
    #[serde(rename = "type")]
    pub type_: String,
    pub project_id: Option<i64>,
    pub unread: bool,
    /// v1 `Thread.feed_states`' `threads.context_size` — same caveat as
    /// [`ThreadBlock::context_size`]: this crate's `threads` table has no such
    /// column yet, so the key is always null.
    pub context_size: Option<f64>,
}

/// One thread's HEAD — v1 tip `api/response/threads.py:26-46` `ThreadBlock`.
///
/// This is the whole of delta A: the read no longer carries the conversation.
/// It names the thread, its state, and the ids of its newest turn-openers
/// (`turns`, OLDEST FIRST, each one the transcript row that opens a turn), so
/// the interface can fetch the turns it actually renders through
/// `GET /api/turns/{id}` instead of receiving every turn of the thread in one
/// body. `turn_id` is gone from this payload under the same rename: the key is
/// now `thread_id`, and `turn_id` means a turn — one message and all the work
/// until the model stops answering it (v1 `262279a8`, "the name `turn_id` is
/// left free for a turn").
///
/// Field order is v1's class order, because that is the order pydantic emits and
/// the order a client reads.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadBlock {
    pub thread_id: i64,
    pub gist: Option<String>,
    pub preview: String,
    pub last_activity_at: Option<String>,
    pub working: bool,
    pub duration_ms: i64,
    pub turns: Vec<i64>,
    pub last_row_id: i64,
    pub has_more: bool,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub channel: Option<String>,
    pub crashed: bool,
    pub cancelled: bool,
    pub archived: bool,
    pub project_id: Option<i64>,
    pub unread: bool,
    /// v1 `Thread.feed_states`' `threads.context_size`, the ratio a previous
    /// turn left behind. The v2 `threads` table has no such column yet — see
    /// `rust/plan/api-read-shapes.md` — so the key is always null; it is never
    /// inferred from anything else.
    pub context_size: Option<f64>,
    /// v1 `AskUser.questions_on(Origin(type, thread_id))` — the asks still
    /// waiting on this thread. v2 has no ask store (`http/actions/asks.rs`), so
    /// this is always the empty list; the key is here because v1's DTO has it.
    pub questions: Vec<crate::dto::response::asks::OpenAskResponse>,
}

/// One turn — v1 tip `api/response/threads.py:55-60` `Turn`, the body of
/// `GET /api/turns/{id}`. `turn_id` is the transcript row that OPENS the turn
/// (the id the caller was handed in `ThreadBlock.turns`), `thread_id` the thread
/// that row's channel belongs to, and `messages` the rows of that one turn.
#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub turn_id: i64,
    pub thread_id: i64,
    pub messages: Vec<crate::dto::contract::message::Message>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadBatch {
    pub blocks: Vec<ThreadBlock>,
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
