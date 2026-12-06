//! `/api/providers/*` — v1 `ProviderApiKey`, `ProviderCatalog`,
//! `ProviderDelegate`, `ProviderListModels`, `ProviderSelected`, `ProviderTest`,
//! `ProviderVision`. All seven are cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::request::provider_models::{ListModelsRequest, ProviderTestRequest};
use crate::dto::request::provider_role::{NullableProviderRef, ProviderRef};
use crate::dto::response::provider_catalog::CatalogEntry;
use crate::dto::response::provider_credential::ProviderCredential;
use crate::dto::response::provider_models::{ListModelsResult, ProviderTestResult};
use crate::dto::response::provider_role::ProviderRole;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/providers/api-key/{id?}` — v1 `ProviderApiKey.get` (`id_type = int`),
/// `ProviderCredential`.
pub async fn api_key(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderCredential> {
    NotBuilt::new("GET /api/providers/api-key")
}

/// `GET /api/providers/catalog/{id?}` — v1 `ProviderCatalog.get`, listing of
/// `CatalogEntry`.
pub async fn catalog(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<CatalogEntry>> {
    NotBuilt::new("GET /api/providers/catalog")
}

/// `GET /api/providers/delegate/{id?}` — v1 `ProviderDelegate.get`,
/// `ProviderRole`.
pub async fn delegate_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/delegate")
}

/// `POST /api/providers/delegate/{id?}` — v1 `ProviderDelegate.post`, body
/// `NullableProviderRef`; `404 "Provider not found"`.
pub async fn delegate_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/delegate")
}

/// `POST /api/providers/list-models/{id?}` — v1 `ProviderListModels.post`, body
/// `ListModelsRequest`, `ListModelsResult`.
pub async fn list_models(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ListModelsRequest>,
) -> NotBuilt<ListModelsResult> {
    NotBuilt::new("POST /api/providers/list-models")
}

/// `GET /api/providers/selected/{id?}` — v1 `ProviderSelected.get`,
/// `ProviderRole`.
pub async fn selected_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/selected")
}

/// `POST /api/providers/selected/{id?}` — v1 `ProviderSelected.post`, body
/// `ProviderRef`; `404 "Provider not found"`.
pub async fn selected_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/selected")
}

/// `POST /api/providers/test/{id?}` — v1 `ProviderTest.post`, body
/// `ProviderTestRequest`, `ProviderTestResult`.
pub async fn test(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<ProviderTestRequest>,
) -> NotBuilt<ProviderTestResult> {
    NotBuilt::new("POST /api/providers/test")
}

/// `GET /api/providers/vision/{id?}` — v1 `ProviderVision.get`, `ProviderRole`.
pub async fn vision_get(Params(_id): Params<Option<String>>) -> NotBuilt<ProviderRole> {
    NotBuilt::new("GET /api/providers/vision")
}

/// `POST /api/providers/vision/{id?}` — v1 `ProviderVision.post`, body
/// `NullableProviderRef`.
pub async fn vision_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<NullableProviderRef>,
) -> NotBuilt<ProviderRole> {
    NotBuilt::new("POST /api/providers/vision")
}
