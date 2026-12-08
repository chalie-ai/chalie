use crate::dto::query::listing::Listing;
use crate::dto::request::projects::ProjectRequest;
use crate::dto::response::projects::ProjectResponse;
use crate::http::rest;
use crate::models::Project;
use laravel::db::{self, FromRow, Values, col};
use laravel::http::Created;
use laravel::model::create;
use laravel::pagination::Paginator;
use laravel::prelude::*;

#[derive(FromRow)]
struct Row {
    id: i64,
    name: String,
    colour: String,
}

impl From<Row> for ProjectResponse {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            name: row.name,
            colour: row.colour,
        }
    }
}

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<ProjectResponse>>> {
    let (per_page, page, offset) = listing.window()?;
    let (per_page, page, offset) = (u64::from(per_page), u64::from(page), u64::from(offset));

    let total = db::table("projects").count().await?;
    let rows = db::query!(
        "SELECT id, name, colour FROM projects ORDER BY name ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Row>()
    .await?;

    let items = rows.into_iter().map(ProjectResponse::from).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<ProjectResponse>> {
    let Ok(number) = id.parse::<i64>() else {
        laravel::abort!(404, "Not found");
    };

    Ok(Json(ProjectResponse::from(row(number).await?)))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<ProjectRequest>,
) -> laravel::Result<Response> {
    let Some(name) = body.name.as_deref() else {
        laravel::abort!(400, "name is required");
    };

    let number = match id.as_str() {
        rest::NEW => None,
        _ => match id.parse::<i64>() {
            Ok(number) => Some(number),
            Err(_) => laravel::abort!(404, "Not found"),
        },
    };

    if clash(name, number).await? {
        laravel::abort!(409, "A project with this name already exists.");
    }

    if let Some(number) = number {
        let mut set = Values::new().set("name", name);

        if let Some(colour) = &body.colour {
            set = set.set("colour", colour.as_str());
        }

        db::table("projects")
            .filter(col("projects.id").eq(number))
            .update(set)
            .await?;

        return Ok(Json(ProjectResponse::from(row(number).await?)).into_response());
    }

    let Some(colour) = body.colour.as_deref() else {
        laravel::abort!(400, "colour is required");
    };

    let created = create!(Project { name, colour }).await?;

    Ok(Created(ProjectResponse::from(row(created.id).await?))
        .with_header("Location", format!("/api/projects/{}", created.id)))
}

async fn clash(name: &str, except: Option<i64>) -> laravel::Result<bool> {
    let ids = db::table("projects")
        .filter(col("projects.name").eq(name))
        .pluck::<i64>("id")
        .await?;

    Ok(ids.iter().any(|id| Some(*id) != except))
}

async fn row(id: i64) -> laravel::Result<Row> {
    let found = db::query!("SELECT id, name, colour FROM projects WHERE id = {id}")
        .select_one_as::<Row>()
        .await?;

    found.or_abort(404)
}
