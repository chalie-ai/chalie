use crate::dto::contract::auth::{AuthStatus, LoginRequest, RegisterRequest, VaultResult};
use crate::dto::contract::error::Error;
use crate::http::gate;
use crate::models::User;
use crate::vault;
use laravel::auth::Auth;
use laravel::db::{self, col};
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

const LOGIN_ATTEMPTS_PER_MINUTE: u32 = 10;

pub async fn status(request: Request) -> laravel::Result<Response> {
    let has_master_account = db::table("users").count().await? > 0;
    let has_providers = db::table("providers").count().await? > 0;
    let has_session = gate::authenticated(&request).await?;
    let vault_state = vault::state().await?;
    let has_vision_provider = db::table("providers")
        .filter(col("providers.supports_vision").eq(1))
        .count()
        .await?
        > 0;

    Ok(Json(AuthStatus {
        has_master_account,
        has_providers,
        has_session,
        vault_state,
        has_vision_provider,
    })
    .into_response())
}

pub async fn register(
    auth: Auth<User>,
    login: ValidRequest<RegisterRequest>,
) -> laravel::Result<Response> {
    if db::table("users").count().await? > 0 {
        return Ok(error(StatusCode::CONFLICT, "Master account already exists"));
    }

    let user = create!(User {
        username: login.username.trim(),
        password_hash: &login.password,
    })
    .await?;

    vault::set_unlocked(true);
    auth.login(&user).await?;

    Ok((
        StatusCode::CREATED,
        Json(VaultResult {
            ok: true,
            vault_state: Some(vault::state().await?),
        }),
    )
        .into_response())
}

pub async fn login(
    auth: Auth<User>,
    login: ValidRequest<LoginRequest>,
) -> laravel::Result<Response> {
    let limit = Limit::per_minute(LOGIN_ATTEMPTS_PER_MINUTE);
    let key = format!("login:{}", login.request().ip());

    if rate_limit::attempt(&key, limit).await?.is_err() {
        return Ok(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many login attempts. Try again later.",
        ));
    }

    let user = match auth
        .validate(login.username.trim(), &login.password)
        .await?
    {
        Some(user) => user,
        None => return Ok(error(StatusCode::UNAUTHORIZED, "Invalid credentials")),
    };

    vault::set_unlocked(true);
    auth.login(&user).await?;

    Ok(Json(VaultResult {
        ok: true,
        vault_state: Some(vault::state().await?),
    })
    .into_response())
}

pub async fn logout(auth: Auth<User>) -> laravel::Result<Response> {
    vault::set_unlocked(false);
    auth.logout().await?;

    Ok(Json(VaultResult {
        ok: true,
        vault_state: None,
    })
    .into_response())
}

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(Error {
            error: message.to_owned(),
            details: None,
        }),
    )
        .into_response()
}
