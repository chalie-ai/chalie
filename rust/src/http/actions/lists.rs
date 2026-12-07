use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ItemRequest;
use crate::dto::response::lists::ListItemResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn items_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<ListItemResponse>>> {
    laravel::abort!(501, "GET /api/lists/items is not implemented");
}

pub async fn items_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ItemRequest>,
) -> laravel::Result<Json<ListItemResponse>> {
    laravel::abort!(501, "POST /api/lists/items is not implemented");
}

pub async fn items_delete(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "DELETE /api/lists/items is not implemented");
}
