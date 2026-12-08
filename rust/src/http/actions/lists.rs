use crate::dto::request::lists::ItemRequest;
use crate::dto::response::lists::ListItemResponse;
use crate::http::rest;
use crate::models::ListItem;
use laravel::db::{self, FromRow, Values, col};
use laravel::http::{Created, NoContent};
use laravel::model::create;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::random;
use laravel::time::Timestamp;

#[derive(FromRow)]
struct ItemRow {
    id: String,
    content: String,
    checked: bool,
    position: i64,
    added_at: Timestamp,
    updated_at: Timestamp,
}

impl From<ItemRow> for ListItemResponse {
    fn from(row: ItemRow) -> Self {
        Self {
            id: row.id,
            content: row.content,
            checked: row.checked,
            position: row.position,
            added_at: rest::iso(row.added_at),
            updated_at: rest::iso(row.updated_at),
        }
    }
}

pub async fn items_get(
    Params(raw): Params<Option<String>>,
) -> laravel::Result<Json<Paginator<ListItemResponse>>> {
    let raw = raw.or_abort(400)?;
    let (list_id, item_id) = composite(&raw);

    if !live(list_id).await? {
        laravel::abort!(404, "Not found");
    }

    let rows = match item_id {
        Some(item_id) => {
            db::query!(
                "SELECT id, content, checked, position, added_at, updated_at
                 FROM list_items
                 WHERE list_id = {list_id} AND id = {item_id} AND removed_at IS NULL
                 ORDER BY position ASC, added_at ASC"
            )
            .select_as::<ItemRow>()
            .await?
        }
        None => {
            db::query!(
                "SELECT id, content, checked, position, added_at, updated_at
                 FROM list_items
                 WHERE list_id = {list_id} AND removed_at IS NULL
                 ORDER BY position ASC, added_at ASC"
            )
            .select_as::<ItemRow>()
            .await?
        }
    };

    let total = rows.len() as u64;
    let items = rows.into_iter().map(ListItemResponse::from).collect();

    Ok(Json(Paginator::new(items, total, total.max(1), 1)))
}

pub async fn items_post(
    Params(raw): Params<Option<String>>,
    Valid(body): Valid<ItemRequest>,
) -> laravel::Result<Response> {
    let raw = raw.or_abort(400)?;

    if raw.contains(':') {
        return revise(&raw, body).await;
    }

    let Some(content) = body.content.as_deref() else {
        laravel::abort!(400, "content is required");
    };

    if !live(&raw).await? {
        laravel::abort!(404, "Not found");
    }

    let position = next_position(&raw).await?;
    let new_id = random(8);
    let created = create!(ListItem {
        id: &new_id,
        list_id: &raw,
        content,
        position,
    })
    .await?;

    touch(&raw).await?;

    let response = ListItemResponse::from(row(&created.list_id, &created.id).await?);
    let location = format!("/api/lists/items/{}:{}", created.list_id, created.id);

    Ok(Created(response).with_header("Location", location))
}

pub async fn items_delete(Params(raw): Params<Option<String>>) -> laravel::Result<NoContent> {
    let raw = raw.as_deref().or_abort(400)?;

    if !raw.contains(':') {
        laravel::abort!(400, "Composite id must be <list_id>:<item_id>");
    }

    let (list_id, item_id) = composite(raw);
    let now = laravel::now().timestamp();
    let removed = db::table("list_items")
        .filter(col("list_items.list_id").eq(list_id))
        .filter(col("list_items.id").eq(item_id.unwrap_or("")))
        .filter(col("list_items.removed_at").is_null())
        .update(Values::new().set("removed_at", now).set("updated_at", now))
        .await?;

    if removed == 0 {
        laravel::abort!(404, "Not found");
    }

    touch(list_id).await?;

    Ok(NoContent)
}

async fn revise(raw: &str, body: ItemRequest) -> laravel::Result<Response> {
    let (list_id, item_id) = composite(raw);
    let item_id = item_id.or_abort(400)?;
    let mut set = Values::new();
    let mut touched = false;

    if let Some(content) = &body.content {
        set = set.set("content", content.as_str());
        touched = true;
    }
    if let Some(checked) = body.checked {
        set = set.set("checked", i64::from(checked));
        touched = true;
    }
    if let Some(position) = body.position {
        set = set.set("position", position);
        touched = true;
    }

    let current = row(list_id, item_id).await?;

    if touched {
        let updated = db::table("list_items")
            .filter(col("list_items.list_id").eq(list_id))
            .filter(col("list_items.id").eq(item_id))
            .filter(col("list_items.removed_at").is_null())
            .update(set.set("updated_at", laravel::now()))
            .await?;

        if updated == 0 {
            laravel::abort!(404, "Not found");
        }

        touch(list_id).await?;

        return Ok(Json(ListItemResponse::from(row(list_id, item_id).await?)).into_response());
    }

    Ok(Json(ListItemResponse::from(current)).into_response())
}

fn composite(raw: &str) -> (&str, Option<&str>) {
    match raw.split_once(':') {
        Some((list_id, item_id)) => (list_id, Some(item_id)),
        None => (raw, None),
    }
}

async fn live(list_id: &str) -> laravel::Result<bool> {
    db::table("lists")
        .filter(col("lists.id").eq(list_id))
        .filter(col("lists.deleted_at").is_null())
        .exists()
        .await
}

async fn row(list_id: &str, item_id: &str) -> laravel::Result<ItemRow> {
    let row = db::query!(
        "SELECT id, content, checked, position, added_at, updated_at
         FROM list_items
         WHERE list_id = {list_id} AND id = {item_id} AND removed_at IS NULL"
    )
    .select_one_as::<ItemRow>()
    .await?;

    row.or_abort(404)
}

async fn next_position(list_id: &str) -> laravel::Result<i64> {
    let top = db::query!(
        "SELECT COALESCE(MAX(position), -1) AS position FROM list_items
         WHERE list_id = {list_id} AND removed_at IS NULL"
    )
    .scalar::<i64>()
    .await?;

    Ok(top.unwrap_or(-1) + 1)
}

async fn touch(list_id: &str) -> laravel::Result<()> {
    db::table("lists")
        .filter(col("lists.id").eq(list_id))
        .update(Values::new().set("updated_at", laravel::now()))
        .await?;

    Ok(())
}
