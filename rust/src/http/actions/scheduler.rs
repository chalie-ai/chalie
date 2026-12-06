//! `/api/scheduler/turns` — v1 `SchedulerTurns` (`actions/scheduler/turns.py`).
//! Cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::response::scheduler_turn::SchedulerTurn;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/scheduler/turns/{id?}` — v1 `SchedulerTurns.get`, listing of
/// `SchedulerTurn`.
pub async fn turns(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<SchedulerTurn>> {
    NotBuilt::new("GET /api/scheduler/turns")
}
