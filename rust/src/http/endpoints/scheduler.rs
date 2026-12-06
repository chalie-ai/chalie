use crate::dto::query::listing::Listing;
use crate::dto::request::scheduler_item::SchedulerItemRequest;
use crate::dto::response::scheduler_item::SchedulerItem;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> NotBuilt<Vec<SchedulerItem>> {
    NotBuilt::new("GET /api/scheduler/all")
}

pub async fn show(Params(_id): Params<String>) -> NotBuilt<SchedulerItem> {
    NotBuilt::new("GET /api/scheduler/{id}")
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<SchedulerItemRequest>,
) -> NotBuilt<SchedulerItem> {
    NotBuilt::new("POST /api/scheduler/{id}")
}

pub async fn destroy(Params(_id): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/scheduler/{id}")
}
