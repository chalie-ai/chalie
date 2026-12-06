use crate::dto::query::listing::Listing;
use crate::dto::request::mcp_settings::McpSettingsUpdate;
use crate::dto::response::mcp_settings::McpServerSettings;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<McpServerSettings>> {
    NotBuilt::new("GET /api/mcp-server/all")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<McpSettingsUpdate>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/mcp-server/{id}")
}
