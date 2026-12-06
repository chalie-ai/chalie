//! `/api/browser/*` — v1 `BrowserHistory`, `BrowserNavigate`, `BrowserProceed`,
//! `BrowserTabs`. All cookie-only.

use crate::dto::query::listing::Listing;
use crate::dto::request::browser::{
    BrowserHistoryRequest, BrowserNavigateRequest, BrowserOpenTabRequest, BrowserProceedRequest,
};
use crate::dto::response::browser::{BrowserTabCreatedResponse, BrowserTabsResponse};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `POST /api/browser/history/{id?}` — v1 `BrowserHistory.post`, body
/// `BrowserHistoryRequest`; `404 "No open tab"`. `204`.
pub async fn history(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserHistoryRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/history")
}

/// `POST /api/browser/navigate/{id?}` — v1 `BrowserNavigate.post`, body
/// `BrowserNavigateRequest`; `404 "No open tab"`. `204`.
pub async fn navigate(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserNavigateRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/navigate")
}

/// `POST /api/browser/proceed/{id?}` — v1 `BrowserProceed.post`, body
/// `BrowserProceedRequest`; `404 "No open tab"`,
/// `409 "The tab no longer shows a certificate warning for that site"`. `204`.
pub async fn proceed(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserProceedRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/browser/proceed")
}

/// `GET /api/browser/tabs/{id?}` — v1 `BrowserTabs.get`, `BrowserTabsResponse`.
pub async fn tabs_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<BrowserTabsResponse> {
    NotBuilt::new("GET /api/browser/tabs")
}

/// `POST /api/browser/tabs/{id?}` — v1 `BrowserTabs.post`, body
/// `BrowserOpenTabRequest`. The only action whose POST may create, so `201`
/// with `BrowserTabCreatedResponse`.
pub async fn tabs_post(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<BrowserOpenTabRequest>,
) -> NotBuilt<BrowserTabCreatedResponse> {
    NotBuilt::new("POST /api/browser/tabs")
}

/// `DELETE /api/browser/tabs/{id?}` — v1 `BrowserTabs.delete`;
/// `409 "A browsing run's tab closes when its run ends"`. `204`.
pub async fn tabs_delete(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("DELETE /api/browser/tabs")
}
