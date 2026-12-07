use sha2::{Digest, Sha256};

use crate::models::{User, WrapperToken};
use crate::vault;
use laravel::auth::Authenticate;
use laravel::cookie::EncryptCookies;
use laravel::db::col;
use laravel::http::{Middleware, MiddlewareGroup, Next, Request, Response};
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::StartSession;
use laravel::time::Timestamp;

pub fn session() -> MiddlewareGroup {
    MiddlewareGroup::new()
        .with(EncryptCookies::default())
        .with(StartSession)
}

pub fn gated() -> MiddlewareGroup {
    session().with(Gate)
}

pub fn page() -> MiddlewareGroup {
    session().with(Authenticate)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Gate;

impl Middleware for Gate {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if authenticated(&request).await? {
            return Ok(next.run(request).await);
        }

        Ok(unauthorized())
    }
}

pub async fn authenticated(request: &Request) -> laravel::Result<bool> {
    if vault::sealed() {
        return Ok(false);
    }

    if request.user::<User>().await?.is_some() {
        return Ok(true);
    }

    Ok(bearer(request).await?.is_some())
}

async fn bearer(request: &Request) -> laravel::Result<Option<String>> {
    let raw = request
        .headers()
        .get("Authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty())
        .map(str::to_owned);

    let Some(raw) = raw else {
        return Ok(None);
    };

    let hash = sha256_hex(raw.as_bytes());

    let Some(mut token) = WrapperToken::query()
        .filter(col("wrapper_tokens.token_hash").eq(hash))
        .filter(col("wrapper_tokens.revoked_at").is_null())
        .first()
        .await?
    else {
        return Ok(None);
    };

    let wrapper_id = token.wrapper_id.clone();
    let last_seen_at: Option<Timestamp> = Some(laravel::now().into());

    update!(token { last_seen_at }).await?;

    Ok(Some(wrapper_id))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "Authentication required" })),
    )
        .into_response()
}
