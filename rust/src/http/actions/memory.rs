use crate::dto::query::memory::MemorySearchQuery;
use crate::dto::response::memory::MemoryHitResponse;
use laravel::prelude::*;

pub async fn search(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<MemorySearchQuery>,
) -> laravel::Result<Json<Vec<MemoryHitResponse>>> {
    laravel::abort!(501, "GET /api/memory/search is not implemented");
}
