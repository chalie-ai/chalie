//! v1: `backend/api/request/asks.py` — pass 1B shape only, no behaviour.

use serde::Deserialize;

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct AskReplyRequest {
    // FRAMEWORK GAP (measured 6 Dec): a `#[laravel::input]` field must implement
    // `validation::__private::Project`, which no data-carrying enum does —
    // `#[derive(Enum)]` covers fieldless enums only. v1's `value` is
    // `StrictBool | QuestionReply | CodeReply | None`, so it cannot be a
    // validated field. It stays `Value` here and the handler re-deserialises it
    // into `AskReplyValue` below, which keeps the shape exact and the union typed.
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct QuestionReply {
    pub labels: Vec<String>,
    pub other: Option<String>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct CodeReply {
    #[validate(required)]
    pub code: String,
}

/// v1: `StrictBool | QuestionReply | CodeReply | None` (`backend/api/request/asks.py:17`).
/// `null` answers a hand-off, `true`/`false` a permission ask; the two structs answer a
/// question ask and a code ask respectively.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum AskReplyValue {
    Allowed(bool),
    Question(QuestionReply),
    Code(CodeReply),
}
