use crate::dto::query::listing::Listing;
use crate::dto::response::mcp_server::McpTestResult;
use crate::dto::response::mcp_tool::{DiscoverableTools, McpTool};
use laravel::prelude::*;

pub async fn discoverable(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<DiscoverableTools>> {
    laravel::abort!(501, "GET /api/mcp-clients/discoverable is not implemented");
}

pub async fn test(Params(_id): Params<Option<String>>) -> laravel::Result<Json<McpTestResult>> {
    laravel::abort!(501, "POST /api/mcp-clients/test is not implemented");
}

pub async fn tools(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<McpTool>>> {
    laravel::abort!(501, "GET /api/mcp-clients/tools is not implemented");
}
