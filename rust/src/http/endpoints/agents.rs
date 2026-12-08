use crate::dto::query::listing::Listing;
use crate::dto::response::agents::AgentResponse;
use laravel::db::{self, FromRow};
use laravel::pagination::Paginator;
use laravel::prelude::*;

#[derive(FromRow)]
struct Row {
    agent_id: i64,
    spawned_by_channel: String,
    spawned_in_turn: i64,
    kind: String,
    prompt: String,
    status: String,
    response_id: Option<i64>,
    turn_id: i64,
    context_id: Option<i64>,
    summary: String,
}

impl From<Row> for AgentResponse {
    fn from(row: Row) -> Self {
        let channel = format!("delegate:{}:{}", row.kind, row.agent_id);

        Self {
            agent_id: row.agent_id,
            spawned_by_channel: row.spawned_by_channel,
            spawned_in_turn: row.spawned_in_turn,
            type_: row.kind,
            prompt: row.prompt,
            status: row.status,
            response_id: row.response_id,
            turn_id: row.turn_id,
            context_id: row.context_id,
            channel,
            summary: row.summary,
        }
    }
}

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<AgentResponse>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let found = db::query!(
        "SELECT COUNT(*) AS total FROM agents a
         WHERE a.status IN ('running', 'waiting')
           AND (a.status = 'running' OR EXISTS (
                 SELECT 1 FROM transcript t
                 WHERE t.id = a.response_id AND t.created_at >= datetime('now', '-7 days')))"
    )
    .select_one()
    .await?;

    let total = found
        .and_then(|row| row.try_get::<i64>("total").ok())
        .and_then(|count| u64::try_from(count).ok())
        .unwrap_or_default();

    let rows = db::query!(
        "SELECT a.agent_id, a.spawned_by_channel, a.spawned_in_turn, a.type AS kind, a.prompt,
            a.status, a.response_id, a.turn_id, a.context_id,
            COALESCE((SELECT c.summary FROM transcript tr
                        JOIN tool_calls c ON c.id = CAST(tr.tool_call_id AS INTEGER)
                       WHERE tr.channel = 'delegate:' || a.type || ':' || a.agent_id
                       ORDER BY tr.id ASC LIMIT 1), '') AS summary
         FROM agents a
         WHERE a.status IN ('running', 'waiting')
           AND (a.status = 'running' OR EXISTS (
                 SELECT 1 FROM transcript t
                 WHERE t.id = a.response_id AND t.created_at >= datetime('now', '-7 days')))
         ORDER BY a.agent_id ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Row>()
    .await?;

    let items = rows.into_iter().map(AgentResponse::from).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}
