//! `/api/policies/blocked` and `/api/policies/reset` — v1 `BlockedAction`,
//! `ResetAction`.

use crate::dto::query::blocked::BlockedQuery;
use crate::dto::query::listing::Listing;
use crate::dto::response::policies::BlockedEntryResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/policies/blocked/{id?}` — v1 `BlockedAction.get`, listing of
/// `BlockedEntryResponse`, `?limit=` 1-500 (default 50).
pub async fn blocked_get(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<BlockedQuery>,
) -> NotBuilt<Vec<BlockedEntryResponse>> {
    NotBuilt::new("GET /api/policies/blocked")
}

/// `DELETE /api/policies/blocked/{id?}` — v1 `BlockedAction.delete`. `204`.
pub async fn blocked_delete(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/policies/blocked")
}

/// `POST /api/policies/reset/{id?}` — v1 `ResetAction.post`. `204`.
pub async fn reset(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/policies/reset")
}
