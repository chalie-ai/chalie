use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_server::McpServerRequest;
use crate::dto::response::mcp_server::McpServer;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<McpServer>> {
    NotBuilt::new("GET /api/mcp-clients/all")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpServerRequest>,
) -> NotBuilt<McpServer> {
    NotBuilt::new("POST /api/mcp-clients/{id}")
}

pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<McpServer> {
    NotBuilt::new("DELETE /api/mcp-clients/{id}")
}
