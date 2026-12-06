//! `/api/memory/search` — v1 `MemorySearch` (`actions/memory/search.py`).

use crate::dto::query::memory::MemorySearchQuery;
use crate::dto::response::memory::MemoryHitResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/memory/search/{id?}` — v1 `MemorySearch.get`, listing of
/// `MemoryHitResponse`. `?q=` is required and non-blank; empty results are a
/// `200` with an empty list, not a 404.
pub async fn search(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<MemorySearchQuery>,
) -> NotBuilt<Vec<MemoryHitResponse>> {
    NotBuilt::new("GET /api/memory/search")
}
