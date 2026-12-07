use laravel::prelude::*;
use serde_json::json;

pub async fn brain_index() -> laravel::Result<Response> {
    laravel::abort!(501, "GET /brain/ is not implemented");
}

pub async fn brain_static(Params(_path): Params<String>) -> laravel::Result<Response> {
    laravel::abort!(501, "GET /brain/{{*path}} is not implemented");
}

#[laravel::auth::page(login)]
pub async fn login_index() -> laravel::Result<Response> {
    laravel::abort!(501, "GET /login/ is not implemented");
}

pub async fn onboarding_index() -> laravel::Result<Response> {
    laravel::abort!(501, "GET /on-boarding/ is not implemented");
}

pub async fn interface_index() -> laravel::Result<Response> {
    laravel::abort!(501, "GET / is not implemented");
}

pub async fn interface_static(Params(path): Params<String>) -> laravel::Result<Response> {
    if path == "api" || path.starts_with("api/") {
        return Ok(Json(json!({ "message": "Not Found" })).with_status(StatusCode::NOT_FOUND));
    }

    laravel::abort!(501, "GET /{{*path}} is not implemented");
}

pub const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
pub const CACHE_NO_STORE: &str = "no-cache, no-store, must-revalidate";
