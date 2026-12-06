//! `/api/tool-calls` — v1 `ToolCallsEndpoint` (`endpoints/tool_calls.py`).
//!
//! Read-only: `get` is the only implemented handler, so `/all` answers 405.
//! `id_type = int`.

use crate::dto::response::tool_calls::ToolCallDetail;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/tool-calls/{id}` — v1 `get`, single `ToolCallDetail`.
pub async fn show(Params(_id): Params<String>) -> NotBuilt<ToolCallDetail> {
    NotBuilt::new("GET /api/tool-calls/{id}")
}
