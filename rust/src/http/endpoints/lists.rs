use crate::dto::query::listing::Listing;
use crate::dto::request::lists::ListRequest;
use crate::dto::response::lists::ListResponse;
use crate::http::rest;
use crate::models::List;
use laravel::db::{self, FromRow, Values, col};
use laravel::http::{Created, NoContent};
use laravel::model::create;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::random;
use laravel::time::Timestamp;

#[derive(FromRow)]
struct Summary {
    id: String,
    name: String,
    list_type: String,
    item_count: i64,
    checked_count: i64,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(FromRow)]
struct Ident {
    id: String,
}

impl From<Summary> for ListResponse {
    fn from(row: Summary) -> Self {
        Self {
            id: row.id,
            name: row.name,
            list_type: row.list_type,
            item_count: row.item_count,
            checked_count: row.checked_count,
            created_at: rest::iso(row.created_at),
            updated_at: rest::iso(row.updated_at),
        }
    }
}

pub async fn all(Query(listing): Query<Listing>) -> laravel::Result<Json<Paginator<ListResponse>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::table("lists")
        .filter(col("lists.deleted_at").is_null())
        .count()
        .await?;

    let rows = db::query!(
        "SELECT id, name, list_type,
            (SELECT COUNT(*) FROM list_items WHERE list_items.list_id = lists.id
                AND list_items.removed_at IS NULL) AS item_count,
            (SELECT COUNT(*) FROM list_items WHERE list_items.list_id = lists.id
                AND list_items.removed_at IS NULL AND list_items.checked = 1) AS checked_count,
            created_at, updated_at
         FROM lists WHERE lists.deleted_at IS NULL
         ORDER BY lists.updated_at DESC
         LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Summary>()
    .await?;

    let items = rows.into_iter().map(ListResponse::from).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<ListResponse>> {
    Ok(Json(ListResponse::from(summary(&id).await?)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<ListRequest>,
) -> laravel::Result<Response> {
    if id != rest::NEW {
        return update(&id, body).await;
    }

    let Some(name) = body.name.as_deref() else {
        laravel::abort!(400, "name is required");
    };
    let list_type = body.list_type.as_deref().unwrap_or("checklist");

    if taken(name, None).await? {
        laravel::abort!(409, "A list with this name already exists.");
    }

    let new_id = random(8);
    let created = create!(List {
        id: &new_id,
        name,
        list_type,
    })
    .await?;

    let response = ListResponse::from(summary(&created.id).await?);

    Ok(Created(response).with_header("Location", format!("/api/lists/{}", created.id)))
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    let now = laravel::now().timestamp();
    let updated = db::table("lists")
        .filter(col("lists.id").eq(&id))
        .filter(col("lists.deleted_at").is_null())
        .update(Values::new().set("deleted_at", now).set("updated_at", now))
        .await?;

    if updated == 0 {
        laravel::abort!(404, "Not found");
    }

    Ok(NoContent)
}

async fn update(id: &str, body: ListRequest) -> laravel::Result<Response> {
    let row = summary(id).await?;
    let mut set = Values::new();
    let mut touched = false;

    if let Some(name) = &body.name {
        if name != &row.name && taken(name, Some(id)).await? {
            laravel::abort!(409, "A list with this name already exists.");
        }

        set = set.set("name", name.as_str());
        touched = true;
    }

    if let Some(list_type) = &body.list_type {
        set = set.set("list_type", list_type.as_str());
        touched = true;
    }

    if touched {
        db::table("lists")
            .filter(col("lists.id").eq(id))
            .update(set.set("updated_at", laravel::now()))
            .await?;
    }

    Ok(Json(ListResponse::from(summary(id).await?)).into_response())
}

async fn summary(id: &str) -> laravel::Result<Summary> {
    let row = db::query!(
        "SELECT id, name, list_type,
            (SELECT COUNT(*) FROM list_items WHERE list_items.list_id = lists.id
                AND list_items.removed_at IS NULL) AS item_count,
            (SELECT COUNT(*) FROM list_items WHERE list_items.list_id = lists.id
                AND list_items.removed_at IS NULL AND list_items.checked = 1) AS checked_count,
            created_at, updated_at
         FROM lists WHERE lists.id = {id} AND lists.deleted_at IS NULL"
    )
    .select_one_as::<Summary>()
    .await?;

    row.or_abort(404)
}

async fn taken(name: &str, except: Option<&str>) -> laravel::Result<bool> {
    let rows = db::query!(
        "SELECT id FROM lists WHERE LOWER(name) = LOWER({name}) AND lists.deleted_at IS NULL"
    )
    .select_as::<Ident>()
    .await?;

    Ok(rows.iter().any(|row| Some(row.id.as_str()) != except))
}
