//! `users` — decision 19's single-user identity table.
//!
//! Not in `backend/schema.sql`: pass 1A's identity migration writes this table by
//! hand, because decision 19 names `users` as the identity table and derives it from
//! `master_account`. One row, no password-reset token, no `email_verified_at`, no
//! per-principal column anywhere else.
//!
//! `password_hash` is a `hash::PasswordHash` and `remember_token` an
//! `auth::RememberToken`. Neither type implements `Serialize`, and `#[model]` derives
//! `Serialize` for every model, so the framework refuses the struct at compile time
//! unless both fields are `#[serde(skip)]`:
//!
//! ```text
//! `password_hash` holds a `PasswordHash`, which never leaves the server:
//! mark the field `#[serde(skip)]`
//! ```
//!
//! That compile-time refusal is the reason the attribute types are used instead of
//! `String`: a hash or a remember token cannot reach an Inertia prop or a JSON
//! response by accident, and `String` columns would.

use laravel::auth::RememberToken;
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::time::Timestamp;

/// The one account. `username` is the login column, so a later
/// `#[derive(Authenticatable)]` needs `#[auth(username)]` on it.
#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub username: String,
    #[serde(skip)]
    pub password_hash: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// `DEFAULT (datetime('now'))`, and nullable in the DDL, so `Option`. `create`
    /// sets it from the connection clock because the field is named `created_at`.
    pub created_at: Option<Timestamp>,
}
