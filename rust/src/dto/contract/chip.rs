use serde::Serialize;
use serde_json::Value;

/// The delegate turn a tool call spawned — v1 tip `api/dto/chip.py:5-12`
/// `DelegateRef`, "addressed the way the threads read takes it". Its key is
/// `thread_id`, not `turn_id`: v1 `262279a8` renamed the subagent reference on
/// tool calls along with everything else that carried a thread's id.
#[derive(Debug, Clone, Serialize)]
pub struct DelegateRef {
    pub channel: String,
    pub thread_id: i64,
    pub working: bool,
    pub crashed: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chip {
    pub id: i64,
    pub tool_name: String,
    pub params: Value,
    pub summary: String,
    pub state: String,
    pub ended_at: Option<String>,
    pub delegate: Option<DelegateRef>,
}
