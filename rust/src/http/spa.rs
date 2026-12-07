use crate::http::envelope::{Envelope, NotBuilt};
use laravel::prelude::*;
use serde_json::json;

pub async fn brain_index() -> NotBuilt<()> {
    NotBuilt::new("GET /brain/")
}

pub async fn brain_static(Params(_path): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("GET /brain/{*path}")
}

#[laravel::auth::page(login)]
pub async fn login_index() -> NotBuilt<()> {
    NotBuilt::new("GET /login/")
}

pub async fn onboarding_index() -> NotBuilt<()> {
    NotBuilt::new("GET /on-boarding/")
}

pub async fn interface_index() -> NotBuilt<()> {
    NotBuilt::new("GET /")
}

pub async fn interface_static(Params(path): Params<String>) -> Response {
    if path == "api" || path.starts_with("api/") {
        return (
            StatusCode::NOT_FOUND,
            Json(Envelope::failure("Not found", None)),
        )
            .into_response();
    }

    NotBuilt::<()>::new("GET /{*path}").into_response()
}

pub const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
pub const CACHE_NO_STORE: &str = "no-cache, no-store, must-revalidate";

pub fn not_found_body() -> serde_json::Value {
    json!({ "success": false, "result": [], "error": "Not found" })
}
