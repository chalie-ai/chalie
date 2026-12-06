use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ItemRequest;
use crate::dto::response::lists::ListItemResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn items_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<ListItemResponse>> {
    NotBuilt::new("GET /api/lists/items")
}

pub async fn items_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ItemRequest>,
) -> NotBuilt<ListItemResponse> {
    NotBuilt::new("POST /api/lists/items")
}

pub async fn items_delete(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/lists/items")
}
