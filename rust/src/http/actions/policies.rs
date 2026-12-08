use crate::dto::query::blocked::BlockedQuery;
use crate::dto::response::policies::BlockedEntryResponse;
use crate::seeders::policy;
use laravel::db::{self, FromRow};
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::http::rest;

#[derive(FromRow)]
struct BlockedRow {
    action_id: String,
    context: String,
    reason: String,
    created_at: Timestamp,
}

pub async fn blocked_get(
    Params(_id): Params<Option<String>>,
    Query(query): Query<BlockedQuery>,
) -> laravel::Result<Json<Paginator<BlockedEntryResponse>>> {
    let limit = u64::from(query.per_page()?);

    let rows = db::query!(
        "SELECT action_id, context, reason, created_at
         FROM policy_blocked_log ORDER BY created_at DESC LIMIT {limit}"
    )
    .select_as::<BlockedRow>()
    .await?;

    let total = rows.len() as u64;
    let items = rows
        .into_iter()
        .map(|row| BlockedEntryResponse {
            created_at: rest::iso(row.created_at),
            action_id: row.action_id,
            context: row.context,
            reason: row.reason,
        })
        .collect();

    Ok(Json(Paginator::new(items, total, total.max(1), 1)))
}

pub async fn blocked_delete(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    db::table("policy_blocked_log").delete().await?;

    Ok(NoContent)
}

pub async fn reset(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    policy::policy().await?;

    Ok(NoContent)
}
