//! `/api/agents` — v1 `AgentsEndpoint` (`endpoints/agents.py`).

use crate::dto::query::listing::Listing;
use crate::dto::response::agents::AgentResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/agents/all` — v1 `AgentsEndpoint.get_all`, listing of `AgentResponse`.
/// `cookie_only_methods = {"get_all"}`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<AgentResponse>> {
    NotBuilt::new("GET /api/agents/all")
}
