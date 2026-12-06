use crate::dto::query::listing::Listing;
use crate::dto::request::browser::{
    BrowserHistoryRequest, BrowserNavigateRequest, BrowserOpenTabRequest, BrowserProceedRequest,
};
use crate::dto::response::browser::{BrowserTabCreatedResponse, BrowserTabsResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn history(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserHistoryRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/history")
}

pub async fn navigate(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserNavigateRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/navigate")
}

pub async fn proceed(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserProceedRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/proceed")
}

pub async fn tabs_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<BrowserTabsResponse> {
    NotBuilt::new("GET /api/browser/tabs")
}

pub async fn tabs_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserOpenTabRequest>,
) -> NotBuilt<BrowserTabCreatedResponse> {
    NotBuilt::new("POST /api/browser/tabs")
}

pub async fn tabs_delete(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/browser/tabs")
}
