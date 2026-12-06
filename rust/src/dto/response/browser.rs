//! v1: `backend/api/response/browser.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct BrowserCertificateErrorResponse {
    pub host: String,
    pub port: i64,
    pub error: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserTabResponse {
    pub id: String,
    pub url: String,
    pub title: String,
    pub opener: String,
    pub origin: Option<crate::dto::response::policies::PermissionOriginResponse>,
    pub certificate_error: Option<BrowserCertificateErrorResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserTabsResponse {
    pub tabs: Vec<BrowserTabResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserTabCreatedResponse {
    pub tab: BrowserTabResponse,
}
