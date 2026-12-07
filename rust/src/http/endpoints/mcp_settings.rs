use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_settings::McpSettingsUpdate;
use crate::dto::response::mcp_settings::McpServerSettings;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<McpServerSettings>>> {
    laravel::abort!(501, "GET /api/mcp-server/all is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpSettingsUpdate>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/mcp-server/{{id}} is not implemented");
}
