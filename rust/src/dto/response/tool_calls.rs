use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub url: String,
    pub title: String,
}

/// One tool call's full record — the read behind an opened row, and behind a rich
/// card that names this call. v1 tip `api/response/tool_calls.py:16-29`
/// `ToolCallDetail` gained `card` at `7c41a42b`: the card's data is carried HERE
/// instead of inside the turn's message, so a card in a reply is a reference to
/// this row and a card plus an opened row share one read.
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
    /// v1 tip's `card: object | None` (`api/response/tool_calls.py:29`): the card
    /// data a result renders as, from `services/rich_media_parser.py::card`. That
    /// parser has no Rust equivalent yet, so this is always `null` — it is never
    /// guessed from the result text. Recorded in `rust/plan/api-read-shapes.md`.
    pub card: Option<Value>,
}
