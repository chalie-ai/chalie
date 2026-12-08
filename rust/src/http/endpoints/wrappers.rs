use crate::dto::query::listing::Listing;
use crate::dto::request::wrapper::WrapperCreate;
use crate::dto::response::wrapper::{Wrapper, WrapperCreated};
use crate::http::rest;
use laravel::db;
use laravel::db::{FromRow, col};
use laravel::http::{Created, NoContent};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::{random, uuid};
use sha2::{Digest, Sha256};

const MISSING: &str = "Wrapper not found";

#[derive(FromRow)]
struct Row {
    id: String,
    wrapper_id: String,
    name: String,
    metadata: String,
    last_seen_at: Option<String>,
    created_at: String,
}

impl From<Row> for Wrapper {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            wrapper_id: row.wrapper_id,
            name: row.name,
            metadata: object(&row.metadata),
            last_seen_at: row.last_seen_at,
            created_at: row.created_at,
        }
    }
}

pub async fn all(Query(listing): Query<Listing>) -> laravel::Result<Json<Paginator<Wrapper>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::table("wrapper_tokens")
        .filter(col("wrapper_tokens.revoked_at").is_null())
        .count()
        .await?;

    let rows = db::query!(
        "SELECT id, wrapper_id, name, metadata, last_seen_at, created_at
         FROM wrapper_tokens WHERE revoked_at IS NULL
         ORDER BY created_at ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Row>()
    .await?;

    let items = rows.into_iter().map(Wrapper::from).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<Wrapper>> {
    Ok(Json(Wrapper::from(one(&id).await?)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<WrapperCreate>,
) -> laravel::Result<Response> {
    if id != rest::NEW {
        laravel::abort!(405, "Method not allowed");
    }

    let raw = random(64);
    let hash = sha256_hex(raw.as_bytes());
    let wrapper_id = format!("wrp_{}", uuid().simple());
    let record = uuid().to_string();
    let now = rest::utc_now();
    let name = &body.name;
    let metadata = body.metadata.to_string();

    db::query!(
        "INSERT INTO wrapper_tokens (id, name, token_hash, wrapper_id, metadata, created_at)
         VALUES ({record}, {name}, {hash}, {wrapper_id}, {metadata}, {now})"
    )
    .insert()
    .await?;

    let location = format!("/api/wrappers/{wrapper_id}");

    Ok(Created(WrapperCreated {
        wrapper_id,
        token: raw,
    })
    .with_header("Location", location)
    .into_response())
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    let now = rest::utc_now();
    let revoked = db::query!(
        "UPDATE wrapper_tokens SET revoked_at = {now} WHERE wrapper_id = {id} AND revoked_at IS NULL"
    )
    .update()
    .await?;

    if revoked == 0 {
        laravel::abort!(404, MISSING);
    }

    Ok(NoContent)
}

async fn one(id: &str) -> laravel::Result<Row> {
    let found = db::query!(
        "SELECT id, wrapper_id, name, metadata, last_seen_at, created_at
         FROM wrapper_tokens WHERE wrapper_id = {id} AND revoked_at IS NULL"
    )
    .select_one_as::<Row>()
    .await?;

    match found {
        Some(row) => Ok(row),
        None => laravel::abort!(404, MISSING),
    }
}

fn object(value: &str) -> serde_json::Value {
    serde_json::from_str(value).unwrap_or_else(|_| serde_json::json!({}))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
