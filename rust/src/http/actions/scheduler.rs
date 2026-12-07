use crate::dto::query::listing::Listing;
use crate::dto::response::scheduler_turn::SchedulerTurn;
use laravel::prelude::*;

pub async fn turns(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<SchedulerTurn>>> {
    laravel::abort!(501, "GET /api/scheduler/turns is not implemented");
}
