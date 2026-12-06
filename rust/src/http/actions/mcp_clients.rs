//! `/api/mcp-clients/*` — v1 `McpDiscoverable`, `McpTest`, `McpTools`.
//!
//! All three are cookie-only and address a server by name (`id_type = str`).

use crate::dto::query::listing::Listing;
use crate::dto::response::mcp_server::McpTestResult;
use crate::dto::response::mcp_tool::{DiscoverableTools, McpTool};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/mcp-clients/discoverable/{id?}` — v1 `McpDiscoverable.get`,
/// `DiscoverableTools`.
pub async fn discoverable(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<DiscoverableTools> {
    NotBuilt::new("GET /api/mcp-clients/discoverable")
}

/// `POST /api/mcp-clients/test/{id?}` — v1 `McpTest.post`; `404 "Server not
/// found"`. `McpTestResult`.
pub async fn test(Params(_id): Params<Option<String>>) -> NotBuilt<McpTestResult> {
    NotBuilt::new("POST /api/mcp-clients/test")
}

/// `GET /api/mcp-clients/tools/{id?}` — v1 `McpTools.get`, listing of `McpTool`.
pub async fn tools(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<McpTool>> {
    NotBuilt::new("GET /api/mcp-clients/tools")
}
