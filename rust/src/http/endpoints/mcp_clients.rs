use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_server::McpServerRequest;
use crate::dto::response::mcp_server::McpServer;
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::http::{Created, NoContent};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::uuid;

const MISSING: &str = "Server not found";

#[derive(FromRow)]
struct Row {
    id: String,
    name: String,
    host: String,
    headers: String,
    enabled: i64,
    created_at: String,
    updated_at: String,
}

impl Row {
    fn dto(&self) -> McpServer {
        McpServer {
            id: self.id.clone(),
            name: self.name.clone(),
            host: self.host.clone(),
            enabled: self.enabled != 0,
            // v1 `McpClientService._server_to_dict` reads its process-local
            // `self._connected` map, written by `ping_and_sync`
            // (`backend/services/mcp_client_service.py:286-330`). Nothing in this
            // binary has ever opened an MCP session — the outbound client is not
            // ported and Cargo.toml has no HTTP client — so `false` is the true
            // value here, not a placeholder. Rewire when the mcp-client pass lands.
            connected: false,
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
        }
    }
}

pub async fn all(Query(listing): Query<Listing>) -> laravel::Result<Json<Paginator<McpServer>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::table("mcp_client_servers").count().await?;
    let rows = db::query!(
        "SELECT id, name, host, headers, enabled, created_at, updated_at
         FROM mcp_client_servers ORDER BY created_at ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Row>()
    .await?;

    let items = rows.iter().map(Row::dto).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<McpServerRequest>,
) -> laravel::Result<Response> {
    if id != rest::NEW {
        return update(&id, &body).await;
    }

    let Some(name) = body.name.as_deref() else {
        laravel::abort!(400, "name is required")
    };
    let Some(host) = body.host.as_deref() else {
        laravel::abort!(400, "host is required")
    };

    let headers = body
        .headers
        .clone()
        .unwrap_or_else(|| serde_json::json!({}))
        .to_string();
    let enabled = i64::from(body.enabled.unwrap_or(true));
    let now = rest::utc_now();

    let rows = db::query!(
        "SELECT id, name, host, headers, enabled, created_at, updated_at
         FROM mcp_client_servers ORDER BY created_at ASC"
    )
    .select_as::<Row>()
    .await?;

    let known = normalized_host(host);
    let number = match rows.iter().find(|row| normalized_host(&row.host) == known) {
        Some(row) => row.id.clone(),
        None => uuid().to_string(),
    };

    db::query!(
        "INSERT INTO mcp_client_servers (id, name, host, headers, enabled, created_at, updated_at)
         VALUES ({number}, {name}, {host}, {headers}, {enabled}, {now}, {now})
         ON CONFLICT (id) DO UPDATE SET name = {name}, host = {host}, headers = {headers},
            enabled = {enabled}, updated_at = {now}"
    )
    .insert()
    .await?;

    let saved = find(&number).await?;
    let location = format!("/api/mcp-clients/{number}");

    Ok(Created(saved.dto())
        .with_header("Location", location)
        .into_response())
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    // v1 `McpClientService.delete_server` (`mcp_client_service.py:273-282`) purges
    // THREE things in this order: the server's `policy` rows (keyed by each of its
    // `mcp_tools.tool_name`, `:535-546`), its `mcp_tools` rows (`:524-533`), then
    // the server row. Only the last one exists here: `mcp_tools` is not in this
    // crate's schema at all, and in v1 it is not even in `chalie.db` — it is the
    // dedicated-file exception `mcp_tools.sqlite` (`services/mcp_tools_db.py:24-35,
    // FileMapperService.get_mcp_tools_db_path`). Reported as a gap; the purge is
    // NOT silently skipped, it is impossible until that table exists.
    let deleted = db::query!("DELETE FROM mcp_client_servers WHERE id = {id}")
        .delete()
        .await?;

    if deleted == 0 {
        laravel::abort!(404, MISSING);
    }

    Ok(NoContent)
}

async fn update(id: &str, body: &McpServerRequest) -> laravel::Result<Response> {
    let row = find(id).await?;
    let name = body.name.clone().unwrap_or(row.name);
    let host = body.host.clone().unwrap_or(row.host);
    let headers = body
        .headers
        .clone()
        .map(|value| value.to_string())
        .unwrap_or(row.headers);
    let now = rest::utc_now();
    let enabled = i64::from(body.enabled.unwrap_or(row.enabled != 0));
    let number = row.id;

    db::query!(
        "UPDATE mcp_client_servers SET name = {name}, host = {host}, headers = {headers},
            enabled = {enabled}, updated_at = {now}
         WHERE id = {number}"
    )
    .update()
    .await?;

    let saved = find(&number).await?;

    Ok(Json(saved.dto()).into_response())
}

async fn find(id: &str) -> laravel::Result<Row> {
    let found = db::query!(
        "SELECT id, name, host, headers, enabled, created_at, updated_at
         FROM mcp_client_servers WHERE id = {id}"
    )
    .select_one_as::<Row>()
    .await?;

    match found {
        Some(row) => Ok(row),
        None => laravel::abort!(404, MISSING),
    }
}

fn normalized_host(host: &str) -> String {
    let raw = host.trim();
    let (scheme, rest) = match raw.split_once("://") {
        Some((scheme, rest)) => (scheme.to_lowercase(), rest),
        None => ("https".to_string(), raw),
    };

    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (userinfo, authority) = match authority.rsplit_once('@') {
        Some((userinfo, hostport)) => (format!("{userinfo}@"), hostport),
        None => (String::new(), authority),
    };

    let (hostname, port) = match authority.rsplit_once(':') {
        Some((hostname, port))
            if !hostname.is_empty()
                && !port.is_empty()
                && port.chars().all(|digit| digit.is_ascii_digit()) =>
        {
            (hostname, Some(port))
        }
        _ => (authority, None),
    };

    let hostname = hostname.to_lowercase();
    let default =
        (scheme == "https" && port == Some("443")) || (scheme == "http" && port == Some("80"));
    let netloc = match port {
        Some(port) if !default => format!("{userinfo}{hostname}:{port}"),
        _ => format!("{userinfo}{hostname}"),
    };

    let (path, query) = match tail.split_once('?') {
        Some((path, query)) => (path, strip_fragment(query)),
        None => (strip_fragment(tail), ""),
    };

    let path = path.trim_end_matches('/');
    let mut key = format!("{scheme}://{netloc}{path}");

    if !query.is_empty() {
        key.push('?');
        key.push_str(query);
    }

    key
}

fn strip_fragment(value: &str) -> &str {
    match value.split_once('#') {
        Some((query, _)) => query,
        None => value,
    }
}
