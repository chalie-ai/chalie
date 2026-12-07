use crate::dto::query::listing::Listing;
use crate::dto::request::scheduler_item::SchedulerItemRequest;
use crate::dto::response::scheduler_item::SchedulerItem;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn all(Query(_listing): Query<Listing>) -> laravel::Result<Json<Vec<SchedulerItem>>> {
    laravel::abort!(501, "GET /api/scheduler/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<SchedulerItem>> {
    laravel::abort!(501, "GET /api/scheduler/{{id}} is not implemented");
}

pub async fn store(
    Params(_id): Params<String>,
    Valid(_body): Valid<SchedulerItemRequest>,
) -> laravel::Result<Json<SchedulerItem>> {
    laravel::abort!(501, "POST /api/scheduler/{{id}} is not implemented");
}

pub async fn destroy(Params(_id): Params<String>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "DELETE /api/scheduler/{{id}} is not implemented");
}
