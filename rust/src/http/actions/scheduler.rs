use crate::dto::query::listing::Listing;
use crate::dto::response::scheduler_turn::SchedulerTurn;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn turns(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<SchedulerTurn>> {
    NotBuilt::new("GET /api/scheduler/turns")
}
