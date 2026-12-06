//! `/api/mcp-server` — v1 `McpSettingsEndpoint` (`endpoints/mcp_settings.py`).
//!
//! Singleton-shaped: `_post_may_create = false`, so `POST /{id}` with a real id
//! is `404 "No per-resource id"`. `id_type = str`.

use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_settings::McpSettingsUpdate;
use crate::dto::response::mcp_settings::McpServerSettings;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/mcp-server/all` — v1 `get_all`, listing of `McpServerSettings`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<McpServerSettings>> {
    NotBuilt::new("GET /api/mcp-server/all")
}

/// `POST /api/mcp-server/{id}` — v1 `post`, body `McpSettingsUpdate`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpSettingsUpdate>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/mcp-server/{id}")
}
