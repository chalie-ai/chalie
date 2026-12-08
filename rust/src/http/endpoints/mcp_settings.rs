use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_settings::McpSettingsUpdate;
use crate::dto::response::mcp_settings::McpServerSettings;
use crate::http::rest;
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;

const ENABLED: &str = "mcp_server_enabled";
const PORT: &str = "mcp_server_port";
const DEFAULT_PORT: i64 = 8462;

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<McpServerSettings>>> {
    let rows = rest::settings(&[ENABLED, PORT]).await?;

    let enabled = match rows.get(ENABLED) {
        Some(value) => !matches!(value.to_ascii_lowercase().as_str(), "false" | "0" | "no"),
        None => true,
    };

    let port = rows
        .get(PORT)
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(DEFAULT_PORT);

    // v1 `McpSettingsEndpoint::get_all` (`api/endpoints/mcp_settings.py:43-54`):
    // the singleton record is served as a one-item listing, so the page math is
    // the caller's `page`/`limit` and the total is always exactly 1.
    // v1 pairs the settings with the LIVE embedded MCP server —
    // `mcp_server.server.listener.listening / .listening_port / .error`
    // (`api/endpoints/mcp_settings.py:43-54`). That server is not ported, so this
    // binary has no listener: `false`/`null`/`null` is the accurate answer, not a
    // stub. The same applies to `store`, which in v1 calls `listener.reconcile()`
    // (`:77`) after writing — here the write is all there is to apply.
    let item = McpServerSettings {
        enabled,
        port,
        listening: false,
        listening_port: None,
        error: None,
    };

    let (per_page, page, _) = listing.window()?;

    let items = if page == 1 { vec![item] } else { Vec::new() };

    Ok(Json(Paginator::new(
        items,
        1,
        u64::from(per_page),
        u64::from(page),
    )))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<McpSettingsUpdate>,
) -> laravel::Result<NoContent> {
    if id != rest::NEW {
        laravel::abort!(404, "Singleton settings record has no per-resource id");
    }

    if let Some(enabled) = body.enabled {
        rest::setting_put(ENABLED, &enabled.to_string()).await?;
    }

    if let Some(port) = body.port {
        rest::setting_put(PORT, &port.to_string()).await?;
    }

    Ok(NoContent)
}
