use crate::dto::query::listing::Listing;
use crate::dto::response::agents::AgentResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<AgentResponse>> {
    NotBuilt::new("GET /api/agents/all")
}
