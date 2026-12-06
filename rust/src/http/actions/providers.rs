use crate::dto::query::listing::Listing;
use crate::dto::request::provider_models::{ListModelsRequest, ProviderTestRequest};
use crate::dto::request::provider_role::{NullableProviderRef, ProviderRef};
use crate::dto::response::provider_catalog::CatalogEntry;
use crate::dto::response::provider_credential::ProviderCredential;
use crate::dto::response::provider_models::{ListModelsResult, ProviderTestResult};
use crate::dto::response::provider_role::ProviderRole;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn api_key(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderCredential> {
    NotBuilt::new("GET /api/providers/api-key")
}

pub async fn catalog(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<CatalogEntry>> {
    NotBuilt::new("GET /api/providers/catalog")
}

pub async fn delegate_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/delegate")
}

pub async fn delegate_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/delegate")
}

pub async fn list_models(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ListModelsRequest>,
) -> NotBuilt<ListModelsResult> {
    NotBuilt::new("POST /api/providers/list-models")
}

pub async fn selected_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/selected")
}

pub async fn selected_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/selected")
}

pub async fn test(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderTestRequest>,
) -> NotBuilt<ProviderTestResult> {
    NotBuilt::new("POST /api/providers/test")
}

pub async fn vision_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/vision")
}

pub async fn vision_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/vision")
}
