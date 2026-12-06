//! `/api/mcp-clients` — v1 `McpClients` (`endpoints/mcp_clients.py`).
//!
//! `id_type = str` (a server name, not a row id), so `{id}` stays a `String`.
//! All three implemented handlers are cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_server::McpServerRequest;
use crate::dto::response::mcp_server::McpServer;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/mcp-clients/all` — v1 `get_all`, listing of `McpServer`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<McpServer>> {
    NotBuilt::new("GET /api/mcp-clients/all")
}

/// `POST /api/mcp-clients/{id}` — v1 `post`: create on `-1`, update on a name.
/// Body `McpServerRequest`; `404 "Server not found"`.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpServerRequest>,
) -> NotBuilt<McpServer> {
    NotBuilt::new("POST /api/mcp-clients/{id}")
}

/// `DELETE /api/mcp-clients/{id}` — v1 `delete`.
pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<McpServer> {
    NotBuilt::new("DELETE /api/mcp-clients/{id}")
}
