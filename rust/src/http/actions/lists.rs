//! `/api/lists/items` — v1 `ListItems` (`actions/lists/items.py`).
//!
//! A nested resource addressed by its parent: v1's docstring names the shape
//! `GET /lists/items/<list_id>`. `ListItems` is one of the few actions whose POST
//! creates (`_post_may_create = true`), so it is the action that can answer 201.

use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ItemRequest;
use crate::dto::response::lists::ListItemResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/lists/items/{id?}` — v1 `ListItems.get`, listing of
/// `ListItemResponse` for the list named by the id.
pub async fn items_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<ListItemResponse>> {
    NotBuilt::new("GET /api/lists/items")
}

/// `POST /api/lists/items/{id?}` — v1 `ListItems.post`, body `ItemRequest`;
/// `201` on the create sentinel.
pub async fn items_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ItemRequest>,
) -> NotBuilt<ListItemResponse> {
    NotBuilt::new("POST /api/lists/items")
}

/// `DELETE /api/lists/items/{id?}` — v1 `ListItems.delete`. `204`.
pub async fn items_delete(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/lists/items")
}
