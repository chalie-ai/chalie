//! `/api/threads` — v1 `ThreadsEndpoint` (`endpoints/threads.py`).
//!
//! `id_type = int`, `max_limit = 120` (the only controller that lifts the base's
//! 100), `_post_may_create = false`, all four handlers cookie-only.

use crate::dto::query::threads::{ThreadListQuery, TurnTargetQuery};
use crate::dto::response::threads::{ThreadSummary, TurnBlock, TurnSendResult, TurnStopResult};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/threads/all` — v1 `get_all`, listing of `ThreadSummary`, filtered
/// by `q`, `archived`, `project` and the `type` scope.
pub async fn all(Query(_query): Query<ThreadListQuery>) -> NotBuilt<Vec<ThreadSummary>> {
    NotBuilt::new("GET /api/threads/all")
}

/// `GET /api/threads/{id}` — v1 `get`, one turn's `TurnBlock`. The single-turn
/// read is the route that may be addressed by `channel` instead of `type`.
pub async fn show(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<TurnBlock> {
    NotBuilt::new("GET /api/threads/{id}")
}

/// `POST /api/threads/{id}` — v1 `post`: the send. `multipart/form-data`, not
/// JSON — `type` and `files` arrive as form fields
/// (`endpoints/threads.py:177` reads `request.files.getlist("files")`, capped at
/// `_MAX_FILES`), so there is no `#[laravel::input]` body struct to attach and
/// the `Request` is taken last. Answers `TurnSendResult`.
pub async fn send(
    Params(_id): Params<String>,
    Query(_scope): Query<ThreadListQuery>,
    _request: Request,
) -> NotBuilt<TurnSendResult> {
    NotBuilt::new("POST /api/threads/{id}")
}

/// `DELETE /api/threads/{id}` — v1 `delete`: stop the turn, `TurnStopResult`.
/// Ack-style — always 200, and may be addressed by `channel`.
pub async fn stop(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<TurnStopResult> {
    NotBuilt::new("DELETE /api/threads/{id}")
}
