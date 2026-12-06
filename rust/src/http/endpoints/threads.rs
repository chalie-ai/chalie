use crate::dto::query::threads::{ThreadListQuery, TurnTargetQuery};
use crate::dto::response::threads::{ThreadSummary, TurnBlock, TurnSendResult, TurnStopResult};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_query): Query<ThreadListQuery>) -> NotBuilt<Vec<ThreadSummary>> {
    NotBuilt::new("GET /api/threads/all")
}

pub async fn show(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<TurnBlock> {
    NotBuilt::new("GET /api/threads/{id}")
}

pub async fn send(
    Params(_id): Params<String>,
    Query(_scope): Query<ThreadListQuery>,
    _request: Request,
) -> NotBuilt<TurnSendResult> {
    NotBuilt::new("POST /api/threads/{id}")
}

pub async fn stop(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<TurnStopResult> {
    NotBuilt::new("DELETE /api/threads/{id}")
}
