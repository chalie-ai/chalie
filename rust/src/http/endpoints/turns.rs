//! `GET /api/turns/{id}` — v1 tip `api/endpoints/turns.py:35-39`, the turn
//! resource added at 7c41a42b beside the thread head that stopped carrying the
//! conversation. One turn of one thread, addressed by the transcript row that
//! OPENS it — the id the head hands out in `ThreadBlock.turns` — and answered with
//! that turn's rows and nothing else.
//!
//! The route takes NO `type`/`channel` scope: a turn addresses itself, because its
//! id is a transcript row and that row carries its own channel
//! (`Transcript.turn_rows`, `models/transcript.py:260-276`, reads the head row and
//! derives both). v1 `TurnsEndpoint` is `cookie_only_methods = {"get"}` like the
//! thread reads it sits beside; here the caller-type gate is a separate open
//! decision (`http/gate.rs`) and is not asserted by this handler.
//!
//! `?fields=` is the whitelist of tool-call argument names the chips may carry.
//! v1 `api/endpoints/turns.py:14` `_FIELD = re.compile(r"[a-z_][a-z0-9_]*")` and
//! `_fields()` at `:17-22` reject every entry outside it with a 400 reading exactly
//! `fields must be parameter names: <comma-joined bad entries>`; that lives on the
//! query DTO ([`TurnFieldsQuery`]) so the rule is stated once, and the list reaches
//! SQL as `json_extract` paths (`ToolCallRead::chips`) rather than as a filter
//! applied after the read.

use crate::dto::query::threads::TurnFieldsQuery;
use crate::dto::response::threads::Turn;
use crate::http::turns;
use laravel::prelude::*;

/// v1 `TurnsEndpoint.get` (`api/endpoints/turns.py:35-39`): the turn, or 404
/// `Not found` when no transcript row has that id, when that row belongs to no
/// thread, or when the id is not an integer — v1's `<int:id>` converter refuses it
/// before the handler is ever reached.
pub async fn show(
    Params(id): Params<String>,
    Query(query): Query<TurnFieldsQuery>,
) -> laravel::Result<Json<Turn>> {
    let Some(start) = id.parse::<i64>().ok() else {
        laravel::abort!(404, "Not found");
    };

    let fields = query.fields()?;

    // v1's `turn()` answers None for a row that opens nothing — and for a row that
    // belongs to no thread — and the route turns that into the uniform 404.
    let Some(turn) = turns::body(start, &fields).await? else {
        laravel::abort!(404, "Not found");
    };

    Ok(Json(turn))
}
