use crate::dto::query::listing::Listing;
use crate::dto::response::agents::AgentResponse;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<AgentResponse>>> {
    laravel::abort!(501, "GET /api/agents/all is not implemented");
}
