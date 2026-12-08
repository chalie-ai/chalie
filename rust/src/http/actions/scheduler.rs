use crate::dto::query::listing::Listing;
use crate::dto::response::scheduler_turn::SchedulerTurn;
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::pagination::Paginator;
use laravel::prelude::*;

#[derive(FromRow)]
struct Turn {
    turn_id: i64,
    gist: Option<String>,
    preview: String,
    minute: String,
    hour: String,
    day: String,
    month: String,
    weekday: String,
}

pub async fn turns(
    Params(id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<SchedulerTurn>>> {
    if !matches!(id.as_deref(), None | Some(rest::NEW)) {
        laravel::abort!(404, "Not found");
    }

    let rows = db::query!(
        "SELECT s.id AS turn_id,
            (SELECT t.summary FROM threads t WHERE t.channel = 'schedule' AND t.turn_id = s.id) AS gist,
            s.message AS preview, s.cron_minute AS minute, s.cron_hour AS hour,
            s.cron_dom AS day, s.cron_month AS month, s.cron_dow AS weekday
         FROM scheduled_items s ORDER BY s.created_at DESC"
    )
    .select_as::<Turn>()
    .await?;

    let items: Vec<SchedulerTurn> = rows
        .into_iter()
        .map(|row| SchedulerTurn {
            turn_id: row.turn_id,
            gist: row.gist,
            preview: row.preview,
            minute: row.minute,
            hour: row.hour,
            day: row.day,
            month: row.month,
            weekday: row.weekday,
        })
        .collect();

    // v1 `SchedulerTurns.get` (`api/actions/scheduler/turns.py:57`): one page,
    // always page 1, with `limit = max(len(items), 1)` and `total = len(items)`.
    // The listing is never paged, and an empty one still reports limit 1.
    let total = u64::try_from(items.len()).unwrap_or(u64::MAX);

    Ok(Json(Paginator::new(items, total, total.max(1), 1)))
}
