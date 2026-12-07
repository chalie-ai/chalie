use crate::dto::query::listing::Listing;
use crate::dto::request::browser::{
    BrowserHistoryRequest, BrowserNavigateRequest, BrowserOpenTabRequest, BrowserProceedRequest,
};
use crate::dto::response::browser::{BrowserTabCreatedResponse, BrowserTabsResponse};
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn history(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserHistoryRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/browser/history is not implemented");
}

pub async fn navigate(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserNavigateRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/browser/navigate is not implemented");
}

pub async fn proceed(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserProceedRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/browser/proceed is not implemented");
}

pub async fn tabs_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<BrowserTabsResponse>> {
    laravel::abort!(501, "GET /api/browser/tabs is not implemented");
}

pub async fn tabs_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserOpenTabRequest>,
) -> laravel::Result<Json<BrowserTabCreatedResponse>> {
    laravel::abort!(501, "POST /api/browser/tabs is not implemented");
}

pub async fn tabs_delete(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "DELETE /api/browser/tabs is not implemented");
}
