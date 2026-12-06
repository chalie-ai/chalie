use crate::dto::query::blocked::BlockedQuery;
use crate::dto::query::listing::Listing;
use crate::dto::response::policies::BlockedEntryResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn blocked_get(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<BlockedQuery>,
) -> NotBuilt<Vec<BlockedEntryResponse>> {
    NotBuilt::new("GET /api/policies/blocked")
}

pub async fn blocked_delete(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/policies/blocked")
}

pub async fn reset(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/policies/reset")
}
