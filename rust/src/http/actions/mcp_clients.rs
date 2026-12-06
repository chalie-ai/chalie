use crate::dto::query::listing::Listing;
use crate::dto::response::mcp_server::McpTestResult;
use crate::dto::response::mcp_tool::{DiscoverableTools, McpTool};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn discoverable(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<DiscoverableTools> {
    NotBuilt::new("GET /api/mcp-clients/discoverable")
}

pub async fn test(Params(_id): Params<Option<String>>) -> NotBuilt<McpTestResult> {
    NotBuilt::new("POST /api/mcp-clients/test")
}

pub async fn tools(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<McpTool>> {
    NotBuilt::new("GET /api/mcp-clients/tools")
}
