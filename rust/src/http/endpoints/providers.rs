use crate::dto::query::listing::Listing;
use crate::dto::request::provider::ProviderRequest;
use crate::dto::response::provider::Provider;
use crate::http::rest;
use laravel::db;
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;

const MISSING: &str = "Provider not found";

pub async fn all(Query(listing): Query<Listing>) -> laravel::Result<Json<Paginator<Provider>>> {
    // The crate's ONE clamp — `crate::dto::query::pagination`, v1
    // `Endpoint::_handle_all` (`api/endpoint.py:310-322`): clamp, never reject.
    let (limit, page, offset) = crate::dto::query::pagination(
        listing.limit.as_deref(),
        listing.page.as_deref(),
        Listing::DEFAULT_LIMIT,
        Listing::MAX_LIMIT,
        Listing::MESSAGE,
    )?;
    let (per_page, page) = (u64::from(limit), u64::from(page));

    // v1 `Providers.get_all` (`backend/api/endpoints/providers.py:61-66`) pages a
    // whole `list_providers_summary()` in Python; this window is the same rows in
    // the same order — `ORDER BY name` comes from `list_summaries`
    // (`backend/models/provider.py:66-84`). `api_key` is never selected: v1's
    // summary computes `has_api_key` and `Provider.from_row` drops the field.
    let total = db::table("providers").count().await?;
    let rows = db::query!(
        "SELECT id, name, platform, model, host, dimensions, timeout, supports_vision, context_window
         FROM providers ORDER BY name ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<rest::ProviderRow>()
    .await?;

    let items = rows.iter().map(rest::ProviderRow::dto).collect();

    Ok(Json(Paginator::new(items, total, per_page, page)))
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<Provider>> {
    Ok(Json(named(&id).await?.dto()))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(_body): Valid<ProviderRequest>,
) -> laravel::Result<Response> {
    // Not a missing primitive so much as a missing dependency: both v1's create
    // and its update leave the service having PROBED the row — `probe_provider`
    // content-verifies vision support (`provider_db_service.py:163-176`) and
    // `_probe_context_window` asks the provider itself for its window
    // (`:181-190`). With no outbound HTTP client in this crate, storing a row
    // with a guessed `supports_vision` and `context_window` is the only thing
    // this handler could do, and v1 never guesses.
    laravel::abort!(501, "POST /api/providers/{id} is not implemented")
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    let row = named(&id).await?;

    // v1 `Providers.delete` (`backend/api/endpoints/providers.py:85-95`): a
    // provider that still pins a role answers the in-use message as a 409, and
    // the delete is otherwise idempotent — a row that is already gone is a no-op
    // that still returns 204.
    if rest::provider_in_use(row.id).await? {
        laravel::abort!(409, rest::PROVIDER_IN_USE);
    }

    db::query!("DELETE FROM providers WHERE id = {row.id}")
        .delete()
        .await?;

    Ok(NoContent)
}

/// The provider one of the id-addressed routes names. v1 addresses providers by
/// `int`, so an id that is not a number never reaches a handler — the router
/// answers it — which is the same 404 raised here.
async fn named(id: &str) -> laravel::Result<rest::ProviderRow> {
    let Ok(number) = id.parse::<i64>() else {
        laravel::abort!(404, MISSING);
    };

    match rest::provider_by_id(number).await? {
        Some(row) => Ok(row),
        None => laravel::abort!(404, MISSING),
    }
}
