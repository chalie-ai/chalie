use crate::dto::contract::auth::{AuthStatus, LoginRequest, RegisterRequest, VaultResult};
use crate::http::gate;
use crate::models::User;
use crate::vault;
use laravel::auth::Auth;
use laravel::db::{self, col};
use laravel::http::Created;
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

const LOGIN_ATTEMPTS_PER_MINUTE: u32 = 10;

pub async fn status(request: Request) -> laravel::Result<Json<AuthStatus>> {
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
    }))
}

pub async fn register(
    auth: Auth<User>,
    login: ValidRequest<RegisterRequest>,
) -> laravel::Result<Created<VaultResult>> {
    if db::table("users").count().await? > 0 {
        laravel::abort!(409, "Master account already exists");
    }

    let user = create!(User {
        username: login.username.trim(),
        password_hash: &login.password,
    })
    .await?;

    // The master-account password IS the vault master password — v1
    // `backend/api/user_auth.py:122-125` runs `vault.initialize(password)` and then
    // `vault.unlock(password)` in that order, and this does the same. `initialize`
    // already caches the DEK it derives, but v1 still calls `unlock` straight after:
    // that second call re-derives the KEK from the password and unwraps the DEK it
    // just wrapped, so it is what PROVES the pair round-trips before a session and
    // an `unlocked` answer are handed out.
    //
    // A failure is v1's 500 with v1's exact text (`:126-134`), the account row is
    // left in place (v1's transaction closed at `:121`, before the vault ran) and no
    // session is created — a half-initialised vault must never look like a
    // registered master. v1 logs the vault error at `:128`; this crate configures no
    // file logger yet (`src/config/` has app/cache/database/session only), so the
    // error text is dropped here and nothing else.
    let password = login.password.as_str();

    if let Err(error) = vault::initialize(password).await {
        let _ = error;
        laravel::abort!(500, "Account created but vault initialization failed");
    }

    if let Err(error) = vault::unlock(password).await {
        let _ = error;
        laravel::abort!(500, "Account created but vault initialization failed");
    }

    auth.login(&user).await?;

    Ok(Created(VaultResult {
        ok: true,
        vault_state: Some(vault::state().await?),
    }))
}

pub async fn login(
    auth: Auth<User>,
    login: ValidRequest<LoginRequest>,
) -> laravel::Result<Json<VaultResult>> {
    let limit = Limit::per_minute(LOGIN_ATTEMPTS_PER_MINUTE);
    let key = format!("login:{}", login.request().ip());

    if rate_limit::attempt(&key, limit).await?.is_err() {
        laravel::abort!(429, "Too many login attempts. Try again later.");
    }

    // v1 `AuthService.login` (`backend/services/auth_service.py:26-58`) checks the
    // password against the account hash FIRST, and that is the only thing that
    // answers 401 — `user_auth.py:176-178` maps `None` to "Invalid credentials".
    // A right password whose vault will not open is `vault_state == "locked"`, and
    // v1 answers that 500 "The vault could not be opened" (`user_auth.py:180-185`):
    // a login that leaves the vault sealed is a server fault, never a bad password,
    // because every gated route would then decrypt nothing.
    let Some(user) = auth
        .validate(login.username.trim(), &login.password)
        .await?
    else {
        laravel::abort!(401, "Invalid credentials");
    };

    // v1 opens through `unlock_or_restore` (`auth_service.py:54`), which rebuilds the
    // live key from a filesystem backup when `vault_config` is missing or corrupt, and
    // treats any outcome other than `unlocked`/`restored` as locked
    // (`:60-66`). The account and its backups are left exactly as they were either way.
    let opened = vault::unlock_or_restore(login.password.as_str())
        .await
        .is_ok_and(|report| {
            report.outcome == vault::OUTCOME_UNLOCKED || report.outcome == vault::OUTCOME_RESTORED
        });

    if !opened {
        laravel::abort!(500, "The vault could not be opened");
    }

    auth.login(&user).await?;

    Ok(Json(VaultResult {
        ok: true,
        vault_state: Some(vault::state().await?),
    }))
}

pub async fn logout(auth: Auth<User>) -> laravel::Result<Json<VaultResult>> {
    // v1 `backend/api/user_auth.py:204-221`: seal the vault BEFORE the session goes,
    // so no later request can decrypt anything after the operator has logged out —
    // that is what makes `Gate`'s sealed check (`src/http/gate.rs:41`) hold against a
    // cookie that is still in the store. A vault error is caught and logged, never
    // fatal to the logout, so the session is destroyed regardless. v1 answers
    // 200 `{"ok": true}` with no `vault_state`, which is what `VaultResult`'s skip on
    // the `Option` gives.
    let _ = vault::lock();

    auth.logout().await?;

    Ok(Json(VaultResult {
        ok: true,
        vault_state: None,
    }))
}
