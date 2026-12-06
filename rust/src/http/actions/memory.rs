use crate::dto::query::memory::MemorySearchQuery;
use crate::dto::response::memory::MemoryHitResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn search(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<MemorySearchQuery>,
) -> NotBuilt<Vec<MemoryHitResponse>> {
    NotBuilt::new("GET /api/memory/search")
}
