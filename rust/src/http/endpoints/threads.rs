use crate::dto::query::threads::{Paged, ThreadListQuery, TurnTargetQuery};
use crate::dto::response::threads::{ThreadBlock, ThreadSummary, TurnSendResult, TurnStopResult};
use crate::http::turns::Filed;
use crate::http::{rest, turns};
use laravel::pagination::Paginator;
use laravel::prelude::*;

/// `GET /api/threads/all` — the collapsed feed, one entry per thread, newest
/// activity first. v1 `ThreadsEndpoint.get_all`.
pub async fn all(
    Query(query): Query<ThreadListQuery>,
) -> laravel::Result<Json<Paginator<ThreadSummary>>> {
    rest::addressed_by_type(query.channel.as_deref())?;

    let kind = query
        .type_
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("user");

    let archived = match query.archived.as_deref() {
        None => None,
        Some("0") => Some(false),
        Some("1") => Some(true),
        Some(_) => laravel::abort!(400, "archived must be 0 or 1"),
    };

    let filed = match query.project.as_deref() {
        None => Filed::Any,
        Some("none") => Filed::Unfiled,
        Some(value) => match value.parse::<i64>() {
            Ok(number) => Filed::Under(number),
            Err(_) => laravel::abort!(400, "project must be none or a project id"),
        },
    };

    let (per_page, page, offset) = query.window()?;

    let (items, total) = turns::listing(
        rest::channel(Some(kind))?,
        kind,
        query.q.as_deref(),
        archived,
        filed,
        u64::from(per_page),
        u64::from(offset),
    )
    .await?;

    Ok(Json(Paginator::new(
        items,
        total,
        u64::from(per_page),
        u64::from(page),
    )))
}

/// `GET /api/threads/{id}` — the thread's head: its state and the ids of its
/// newest turns, no conversation. v1 tip `ThreadsEndpoint.get`
/// (`api/endpoints/threads.py:82`) answers `ThreadPage.from_query()`'s window,
/// so `?limit=` and `?before=` are read here through [`Paged::page`] and an
/// unreadable one is a 400 naming the argument. An unknown thread answers a block
/// of nothing, never a 404; each turn the block names is read by
/// `GET /api/turns/{id}`.
pub async fn show(
    Params(id): Params<String>,
    Query(scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<ThreadBlock>> {
    let channel = rest::target(scope.type_.as_deref(), scope.channel.as_deref())?;
    let page = scope.page()?;

    let Ok(thread) = id.parse::<i64>() else {
        laravel::abort!(404, "Not found");
    };

    Ok(Json(turns::block(&channel, thread, &page).await?))
}

/// `POST /api/threads/{id}` — the send.
pub async fn send(
    Params(_id): Params<String>,
    Query(_scope): Query<ThreadListQuery>,
    _request: Request,
) -> laravel::Result<Json<TurnSendResult>> {
    laravel::abort!(501, "POST /api/threads/{{id}} is not implemented");
}

/// `DELETE /api/threads/{id}` — the interrupt.
pub async fn stop(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<TurnStopResult>> {
    laravel::abort!(501, "DELETE /api/threads/{{id}} is not implemented");
}
