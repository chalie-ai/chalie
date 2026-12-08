use crate::dto::query::listing::Listing;
use crate::dto::response::mcp_server::McpTestResult;
use crate::dto::response::mcp_tool::{DiscoverableTools, McpTool};
use laravel::pagination::Paginator;
use laravel::prelude::*;

pub async fn discoverable(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<DiscoverableTools>> {
    // v1 `McpClientService.get_connected_mcp_tool_names()`
    // (`backend/services/mcp_client_service.py:368-382`) joins TWO tables and one
    // process-local map: `mcp_client_servers WHERE enabled=1`, the `_connected`
    // dict written by `ping_and_sync`, and `mcp_tools.tool_name` for those servers.
    // `mcp_tools` is absent from this crate's schema — and in v1 it is not in
    // `chalie.db` either, it is the dedicated-file exception `mcp_tools.sqlite`
    // (`services/mcp_tools_db.py:24-35`, DDL `id, server_id, tool_name UNIQUE,
    // summary, raw_schema` + `idx_mcp_tools_server`). Reported; not hand-rolled.
    laravel::abort!(501, "GET /api/mcp-clients/discoverable is not implemented");
}

pub async fn test(Params(_id): Params<Option<String>>) -> laravel::Result<Json<McpTestResult>> {
    // Outbound: v1 `ping_and_sync` opens a real MCP session
    // (`mcp_client_service.py:286+` via `_async_list_tools`, `:115-146` —
    // `create_mcp_http_client` + `streamable_http_client` + `ClientSession.initialize()`),
    // rewrites the `mcp_tools` index and answers `{connected, tool_count, error}`.
    // No HTTP/MCP client dependency in Cargo.toml, and the write target does not exist.
    laravel::abort!(501, "POST /api/mcp-clients/test is not implemented");
}

pub async fn tools(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<McpTool>>> {
    // DB-only in shape — v1 `get_server_tools` (`mcp_client_service.py:333-347`)
    // selects `tool_name, summary, raw_schema` from `mcp_tools` for the server,
    // `ORDER BY tool_name`, and `actions/mcp_clients/tools.py:33-38` pages it as
    // `page=1, limit=max(len,1), total=len` after a `get_server` 404
    // ("Server not found"). Blocked ONLY on the missing `mcp_tools` table (and its
    // separate-file connection): give the routes lane that table on the default
    // connection and this handler is ~15 lines.
    laravel::abort!(501, "GET /api/mcp-clients/tools is not implemented");
}
