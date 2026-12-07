use crate::dto::query::threads::{ThreadListQuery, TurnTargetQuery};
use crate::dto::response::threads::{ThreadSummary, TurnBlock, TurnSendResult, TurnStopResult};
use laravel::prelude::*;

pub async fn all(
    Query(_query): Query<ThreadListQuery>,
) -> laravel::Result<Json<Vec<ThreadSummary>>> {
    laravel::abort!(501, "GET /api/threads/all is not implemented");
}

pub async fn show(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<TurnBlock>> {
    laravel::abort!(501, "GET /api/threads/{{id}} is not implemented");
}

pub async fn send(
    Params(_id): Params<String>,
    Query(_scope): Query<ThreadListQuery>,
    _request: Request,
) -> laravel::Result<Json<TurnSendResult>> {
    laravel::abort!(501, "POST /api/threads/{{id}} is not implemented");
}

pub async fn stop(
    Params(_id): Params<String>,
    Query(_scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<TurnStopResult>> {
    laravel::abort!(501, "DELETE /api/threads/{{id}} is not implemented");
}
