use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_server::McpServerRequest;
use crate::dto::response::mcp_server::McpServer;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<McpServer>>> {
    laravel::abort!(501, "GET /api/mcp-clients/all is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpServerRequest>,
) -> laravel::Result<Json<McpServer>> {
    laravel::abort!(501, "POST /api/mcp-clients/{{id}} is not implemented");
}

pub async fn destroy(Params(_id): Params<String>) -> laravel::Result<Json<McpServer>> {
    laravel::abort!(501, "DELETE /api/mcp-clients/{{id}} is not implemented");
}
