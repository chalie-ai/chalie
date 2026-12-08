use crate::dto::query::listing::Listing;
use crate::dto::request::scheduler_item::SchedulerItemRequest;
use crate::dto::response::scheduler_item::SchedulerItem;
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::http::{Created, NoContent};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};

const MISSING: &str = "Scheduled item not found";

#[derive(FromRow)]
struct Item {
    id: i64,
    message: String,
    start_at: String,
    cron_minute: String,
    cron_hour: String,
    cron_dom: String,
    cron_month: String,
    cron_dow: String,
    enabled: i64,
    channel: Option<String>,
    created_by_session: Option<String>,
    created_at: Timestamp,
}

impl From<Item> for SchedulerItem {
    fn from(item: Item) -> Self {
        Self {
            id: item.id,
            message: item.message,
            start_at: shown(&item.start_at),
            minute: item.cron_minute,
            hour: item.cron_hour,
            day: item.cron_dom,
            month: item.cron_month,
            weekday: item.cron_dow,
            enabled: item.enabled,
            channel: item.channel,
            created_by_session: item.created_by_session,
            created_at: rest::iso(item.created_at),
        }
    }
}

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<SchedulerItem>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::table("scheduled_items").count().await?;
    let rows = db::query!(
        "SELECT id, message, start_at, cron_minute, cron_hour, cron_dom, cron_month, cron_dow,
            enabled, channel, created_by_session, created_at
         FROM scheduled_items ORDER BY created_at DESC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Item>()
    .await?;

    let items = rows.into_iter().map(SchedulerItem::from).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<SchedulerItem>> {
    Ok(Json(SchedulerItem::from(one(&id).await?)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<SchedulerItemRequest>,
) -> laravel::Result<Response> {
    if id == rest::NEW {
        return create(&body).await;
    }

    update(&id, &body).await
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    let Some(number) = parse_id(&id) else {
        laravel::abort!(404, MISSING)
    };

    let deleted = db::query!("DELETE FROM scheduled_items WHERE id = {number}")
        .delete()
        .await?;

    if deleted == 0 {
        laravel::abort!(404, MISSING);
    }

    Ok(NoContent)
}

async fn create(body: &SchedulerItemRequest) -> laravel::Result<Response> {
    let start_at = match &body.start_at {
        Some(value) => match parse_local(value) {
            Some(stamp) => rest::iso(stamp),
            None => laravel::abort!(422, "start_at is not a valid datetime"),
        },
        None => rest::iso(laravel::now().timestamp()),
    };

    let message = &body.message;
    let minute = &body.minute;
    let hour = &body.hour;
    let day = &body.day;
    let month = &body.month;
    let weekday = &body.weekday;
    let channel = &body.channel;
    let enabled = i64::from(body.enabled);

    let created = db::query!(
        "INSERT INTO scheduled_items (message, start_at, cron_minute, cron_hour, cron_dom, cron_month,
            cron_dow, enabled, channel)
         VALUES ({message}, {start_at}, {minute}, {hour}, {day}, {month}, {weekday}, {enabled}, {channel})"
    )
    .insert_returning_id()
    .await?;

    let Some(number) = created else {
        laravel::abort!(500, "Failed to create scheduled item");
    };

    let item = one(&number.to_string()).await?;
    let location = format!("/api/scheduler/{number}");

    Ok(Created(SchedulerItem::from(item))
        .with_header("Location", location)
        .into_response())
}

async fn update(id: &str, body: &SchedulerItemRequest) -> laravel::Result<Response> {
    let Some(number) = parse_id(id) else {
        laravel::abort!(404, MISSING)
    };

    let item = one(id).await?;

    let start_at = match &body.start_at {
        Some(value) => match parse_local(value) {
            Some(stamp) => rest::iso(stamp),
            None => laravel::abort!(422, "start_at is not a valid datetime"),
        },
        None => item.start_at.clone(),
    };

    let message = &body.message;
    let minute = &body.minute;
    let hour = &body.hour;
    let day = &body.day;
    let month = &body.month;
    let weekday = &body.weekday;
    let enabled = i64::from(body.enabled);

    db::query!(
        "UPDATE scheduled_items SET message = {message}, start_at = {start_at}, cron_minute = {minute},
            cron_hour = {hour}, cron_dom = {day}, cron_month = {month}, cron_dow = {weekday},
            enabled = {enabled}
         WHERE id = {number}"
    )
    .update()
    .await?;

    let saved = one(&number.to_string()).await?;

    Ok(Json(SchedulerItem::from(saved)).into_response())
}

async fn one(id: &str) -> laravel::Result<Item> {
    let Some(number) = parse_id(id) else {
        laravel::abort!(404, MISSING)
    };

    let found = db::query!(
        "SELECT id, message, start_at, cron_minute, cron_hour, cron_dom, cron_month, cron_dow,
            enabled, channel, created_by_session, created_at
         FROM scheduled_items WHERE id = {number}"
    )
    .select_one_as::<Item>()
    .await?;

    match found {
        Some(item) => Ok(item),
        None => laravel::abort!(404, MISSING),
    }
}

fn parse_id(id: &str) -> Option<i64> {
    id.parse::<i64>().ok()
}

fn shown(value: &str) -> Option<String> {
    let stamp = parse_local(value)?;

    Some(
        stamp
            .to_zoned_datetime(tz::TimeZone::UTC)
            .strftime("%Y-%m-%dT%H:%M:%S%z")
            .to_string(),
    )
}

fn parse_local(value: &str) -> Option<Timestamp> {
    let zone = tz::TimeZone::UTC;
    let text = value.trim().replace(' ', "T");

    if let Ok(stamp) = text.parse::<Timestamp>() {
        return Some(stamp);
    }
    if let Ok(wall) = text.parse::<civil::DateTime>() {
        return zone.to_timestamp(wall).ok();
    }

    text.parse::<civil::Date>()
        .ok()
        .and_then(|date| zone.to_timestamp(civil::DateTime::from(date)).ok())
}
