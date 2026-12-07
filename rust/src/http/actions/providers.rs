use crate::dto::query::listing::Listing;
use crate::dto::request::provider_models::{ListModelsRequest, ProviderTestRequest};
use crate::dto::request::provider_role::{NullableProviderRef, ProviderRef};
use crate::dto::response::provider_catalog::CatalogEntry;
use crate::dto::response::provider_credential::ProviderCredential;
use crate::dto::response::provider_models::{ListModelsResult, ProviderTestResult};
use crate::dto::response::provider_role::ProviderRole;
use laravel::prelude::*;

pub async fn api_key(
    Params(_id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderCredential>> {
    laravel::abort!(501, "GET /api/providers/api-key is not implemented");
}

pub async fn catalog(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<CatalogEntry>>> {
    laravel::abort!(501, "GET /api/providers/catalog is not implemented");
}

pub async fn delegate_get(
    Params(_id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "GET /api/providers/delegate is not implemented");
}

pub async fn delegate_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "POST /api/providers/delegate is not implemented");
}

pub async fn list_models(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ListModelsRequest>,
) -> laravel::Result<Json<ListModelsResult>> {
    laravel::abort!(501, "POST /api/providers/list-models is not implemented");
}

pub async fn selected_get(
    Params(_id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "GET /api/providers/selected is not implemented");
}

pub async fn selected_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "POST /api/providers/selected is not implemented");
}

pub async fn test(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderTestRequest>,
) -> laravel::Result<Json<ProviderTestResult>> {
    laravel::abort!(501, "POST /api/providers/test is not implemented");
}

pub async fn vision_get(
    Params(_id): Params<Option<String>>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "GET /api/providers/vision is not implemented");
}

pub async fn vision_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> laravel::Result<Json<ProviderRole>> {
    laravel::abort!(501, "POST /api/providers/vision is not implemented");
}
