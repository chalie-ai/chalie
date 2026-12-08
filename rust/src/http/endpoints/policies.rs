use crate::dto::query::listing::Listing;
use crate::dto::request::policies::PolicyUpsertRequest;
use crate::dto::response::policies::PolicyResponse;
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;

const CHANNELS: [&str; 3] = ["chat", "subconscious", "external_agent"];
const SETTINGS: [&str; 4] = ["internal", "allow", "ask", "deny"];
const INTERNAL: [&str; 30] = [
    "agent_status",
    "browser",
    "chalie_docs",
    "chat_history_compactor",
    "code_agent",
    "delete_graph",
    "find_skills",
    "find_tools",
    "image_preview",
    "list_agents",
    "mcp_tools",
    "message_parent",
    "message_subagent",
    "news",
    "pim",
    "plan",
    "read",
    "recall",
    "review_tool_calls",
    "review_transcript",
    "save_graph",
    "save_map",
    "save_synthesis",
    "search",
    "skill_manager",
    "stop_subagent",
    "subtask",
    "web_browse",
    "web_fetch",
    "web_search",
];

#[derive(FromRow)]
struct Row {
    channel: String,
    permission: String,
    setting: String,
}

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<PolicyResponse>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::query!("SELECT COUNT(*) AS count FROM policy WHERE setting <> 'internal'")
        .scalar::<i64>()
        .await?
        .unwrap_or_default() as u64;

    let rows = db::query!(
        "SELECT channel, permission, setting FROM policy
         WHERE setting <> 'internal'
         ORDER BY channel ASC, permission ASC
         LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Row>()
    .await?;

    let items = rows
        .into_iter()
        .map(|row| {
            let permission = row.permission.as_str();
            let label = match permission.split_once('.') {
                Some((_, action)) => rest::humanize(action),
                None => rest::humanize(permission),
            };

            PolicyResponse {
                label,
                channel: row.channel,
                permission: row.permission,
                setting: row.setting,
                group: None,
            }
        })
        .collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<PolicyUpsertRequest>,
) -> laravel::Result<NoContent> {
    if id != rest::NEW {
        laravel::abort!(405, "Method not allowed");
    }

    if !CHANNELS.contains(&body.channel.as_str()) {
        laravel::abort!(
            422,
            "channel must be one of: chat, subconscious, external_agent"
        );
    }

    if !SETTINGS.contains(&body.setting.as_str()) {
        laravel::abort!(422, "setting must be one of: internal, allow, ask, deny");
    }

    let base = body.permission.split('.').next().unwrap_or_default();

    if base.is_empty() || INTERNAL.contains(&base) {
        laravel::abort!(422, "permission is internal and cannot be gated");
    }

    let channel = body.channel.as_str();
    let permission = body.permission.as_str();
    let setting = body.setting.as_str();

    db::query!(
        "INSERT INTO policy (channel, permission, setting)
            VALUES ({channel}, {permission}, {setting})
         ON CONFLICT (channel, permission) DO UPDATE SET setting = excluded.setting"
    )
    .insert()
    .await?;

    Ok(NoContent)
}
