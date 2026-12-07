use crate::dto::query::blocked::BlockedQuery;
use crate::dto::query::listing::Listing;
use crate::dto::response::policies::BlockedEntryResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn blocked_get(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<BlockedQuery>,
) -> laravel::Result<Json<Vec<BlockedEntryResponse>>> {
    laravel::abort!(501, "GET /api/policies/blocked is not implemented");
}

pub async fn blocked_delete(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "DELETE /api/policies/blocked is not implemented");
}

pub async fn reset(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/policies/reset is not implemented");
}
