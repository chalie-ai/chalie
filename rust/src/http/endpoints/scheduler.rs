//! `/api/scheduler` — v1 `Scheduler` (`endpoints/scheduler.py`).
//!
//! `id_type = int`; all four handlers are cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::request::scheduler_item::SchedulerItemRequest;
use crate::dto::response::scheduler_item::SchedulerItem;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/scheduler/all` — v1 `get_all`, listing of `SchedulerItem`.
pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<SchedulerItem>> {
    NotBuilt::new("GET /api/scheduler/all")
}

/// `GET /api/scheduler/{id}` — v1 `get`, single `SchedulerItem`.
pub async fn show(Params(_id): Params<String>) -> NotBuilt<SchedulerItem> {
    NotBuilt::new("GET /api/scheduler/{id}")
}

/// `POST /api/scheduler/{id}` — v1 `post`, body `SchedulerItemRequest`;
/// `404` when the item is gone.
pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<SchedulerItemRequest>,
) -> NotBuilt<SchedulerItem> {
    NotBuilt::new("POST /api/scheduler/{id}")
}

/// `DELETE /api/scheduler/{id}` — v1 `delete`, documented as `204 No Content`.
pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/scheduler/{id}")
}
