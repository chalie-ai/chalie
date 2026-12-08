use crate::dto::query::listing::Listing;
use crate::dto::request::provider_models::{ListModelsRequest, ProviderTestRequest};
use crate::dto::request::provider_role::{NullableProviderRef, ProviderRef};
use crate::dto::response::provider_catalog::CatalogEntry;
use crate::dto::response::provider_credential::ProviderCredential;
use crate::dto::response::provider_models::{ListModelsResult, ProviderTestResult};
use crate::dto::response::provider_role::ProviderRole;
use crate::http::rest;
use laravel::pagination::Paginator;
use laravel::prelude::*;

const MISSING: &str = "Provider not found";

pub async fn api_key(
    Params(id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderCredential>> {
    // v1 `ProviderApiKey.get` (`backend/api/actions/providers/api_key.py:44-58`):
    // only the id-addressed form means anything, and the key is read through the
    // same accessor every other provider read path uses — `get_provider_by_id`,
    // which unseals `providers.api_key` and answers null when the row stores no
    // key or the vault will not open.
    let Some(raw) = id.as_deref().filter(|value| *value != rest::NEW) else {
        laravel::abort!(404, "Not found");
    };

    let Ok(number) = raw.parse::<i64>() else {
        laravel::abort!(404, "Not found");
    };

    let row = match rest::provider_secret(number).await? {
        Some(row) => row,
        None => laravel::abort!(404, MISSING),
    };

    let unsealed = row.unsealed();

    // v1 keeps the two failure modes apart here — `provider_db_service.py:82-88`
    // logs "[Provider] Decrypt failed for provider id=%s" and marks the row with
    // `decrypt_failed` — but BOTH answer a null `api_key`: the credential DTO has no
    // such field (`api/response/provider_credential.py`) and `Provider.from_row`
    // strips the credential entirely, so the flag must not reach this body. Only the
    // log line is missing here, because this crate configures no logger.
    Ok(Json(ProviderCredential {
        id: row.id,
        api_key: unsealed.api_key,
    }))
}

pub async fn catalog(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<CatalogEntry>>> {
    // v1 builds the catalog off `services.llm_clients.registry.PROVIDER_CLASSES`
    // (`backend/services/provider_catalog_service.py:18-30`) — every field is
    // read off the client class that would serve the provider, so the list is a
    // view over the provider-client subsystem, not a table. Hand-copying those
    // presets into the HTTP layer is exactly what that module refuses to do.
    laravel::abort!(501, "GET /api/providers/catalog is not implemented")
}

pub async fn delegate_get(
    Params(id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderRole>> {
    rest::sentinel(id.as_deref())?;

    let (provider, source) = rest::delegate_provider().await?;

    Ok(Json(ProviderRole {
        provider: provider.as_ref().map(crate::http::rest::ProviderRow::dto),
        source: source.to_string(),
    }))
}

pub async fn delegate_post(
    Params(id): Params<Option<String>>,
    Valid(body): Valid<NullableProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    // v1 `ProviderDelegate.post` (`backend/api/actions/providers/delegate.py:47-71`):
    // clearing the pin deletes the setting and then answers whatever resolves
    // next — the main provider, `auto` — because delegate turns are never
    // disabled, only re-parented.
    rest::sentinel(id.as_deref())?;

    let Some(number) = body.provider_id else {
        rest::setting_delete(rest::DELEGATE).await?;

        let (provider, source) = rest::delegate_provider().await?;

        return Ok(Json(ProviderRole {
            provider: provider.as_ref().map(rest::ProviderRow::dto),
            source: source.to_string(),
        }));
    };

    let row = match rest::provider_by_id(number).await? {
        Some(row) => row,
        None => laravel::abort!(404, MISSING),
    };

    rest::setting_set(
        rest::DELEGATE,
        &number.to_string(),
        "int",
        "ID of the provider used for subagent (delegate) turns",
    )
    .await?;

    Ok(Json(ProviderRole {
        provider: Some(row.dto()),
        source: "explicit".to_string(),
    }))
}

pub async fn list_models(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ListModelsRequest>,
) -> laravel::Result<Json<ListModelsResult>> {
    // Outbound: v1 asks the provider for its model list. No HTTP client here.
    laravel::abort!(501, "POST /api/providers/list-models is not implemented")
}

pub async fn selected_get(
    Params(id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderRole>> {
    // v1 `ProviderSelected.get` (`backend/api/actions/providers/selected.py:45-51`):
    // `selected` has no auto-fallback, so the source is `explicit` or `none`.
    rest::sentinel(id.as_deref())?;

    let provider = rest::selected_provider().await?;

    Ok(Json(ProviderRole {
        provider: provider.as_ref().map(rest::ProviderRow::dto),
        source: if provider.is_some() {
            "explicit"
        } else {
            "none"
        }
        .to_string(),
    }))
}

pub async fn selected_post(
    Params(id): Params<Option<String>>,
    Valid(body): Valid<ProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    // v1 `ProviderSelected.post` (`backend/api/actions/providers/selected.py:53-63`):
    // the id must name a real row, then `Setting.set('selected_provider_id', …)`.
    rest::sentinel(id.as_deref())?;

    let row = match rest::provider_by_id(body.provider_id).await? {
        Some(row) => row,
        None => laravel::abort!(404, MISSING),
    };

    rest::setting_set(
        rest::SELECTED,
        &body.provider_id.to_string(),
        "int",
        "ID of the active LLM provider",
    )
    .await?;

    Ok(Json(ProviderRole {
        provider: Some(row.dto()),
        source: "explicit".to_string(),
    }))
}

pub async fn test(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderTestRequest>,
) -> laravel::Result<Json<ProviderTestResult>> {
    // Outbound: v1 opens a real chat call against the provider. No HTTP client here.
    laravel::abort!(501, "POST /api/providers/test is not implemented")
}

pub async fn vision_get(Params(id): Params<Option<String>>) -> laravel::Result<Json<ProviderRole>> {
    rest::sentinel(id.as_deref())?;

    let (provider, source) = rest::vision_provider().await?;

    Ok(Json(ProviderRole {
        provider: provider.as_ref().map(rest::ProviderRow::dto),
        source: source.to_string(),
    }))
}

pub async fn vision_post(
    Params(id): Params<Option<String>>,
    Valid(body): Valid<NullableProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    // v1 `ProviderVision.post` (`backend/api/actions/providers/vision.py:53-76`):
    // clearing the pin answers `none` outright — unlike delegate, vision has a
    // real off state — and pinning a row that does not support vision is a 400.
    rest::sentinel(id.as_deref())?;

    let Some(number) = body.provider_id else {
        rest::setting_delete(rest::VISION).await?;

        return Ok(Json(ProviderRole {
            provider: None,
            source: "none".to_string(),
        }));
    };

    let row = match rest::provider_by_id(number).await? {
        Some(row) => row,
        None => laravel::abort!(404, MISSING),
    };

    if !row.supports_vision {
        laravel::abort!(400, "Provider does not support vision");
    }

    rest::setting_set(
        rest::VISION,
        &number.to_string(),
        "int",
        "ID of the provider used for image understanding",
    )
    .await?;

    Ok(Json(ProviderRole {
        provider: Some(row.dto()),
        source: "explicit".to_string(),
    }))
}
