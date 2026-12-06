//! `auth_sessions` — v1's login-session row (`schema.sql:74`,
//! `2026_12_02_000550_create_auth_sessions_table.rs:30`).
//!
//! THE KEY IS THE TOKEN, AND IT IS A HASH
//! --------------------------------------
//! There is no `id` column: `token TEXT PRIMARY KEY` is the key, so `#[key]` marks it —
//! the documented override for a key that is not named `id` (the macro otherwise says
//! "a model needs a key: add an `id` field, or mark the key field `#[key]`",
//! `laravel-rust-model-macros-0.2.0/src/model.rs:1493`). It is a `String`, hence
//! `KeySource::Input` (`laravel-rust-database-0.2.0/src/model/mod.rs:324`): a create must
//! supply it, and `AuthSession::find(token)` is the only lookup v1 does.
//!
//! `token` holds the SHA-256 hex digest of the bearer token, never the token itself
//! (`backend/services/auth_session_service.py:20`, `_hash_session_token`), so the field
//! is plain `String` and NOT `#[serde(skip)]`-protected the way `users.password_hash`
//! is: a digest of an expiring session id is not key material, and v1 itself returns it
//! from the query at `:58`. Say so in the review, not in code.
//!
//! ONLY `created_at` — plus one ordinary timestamp
//! -----------------------------------------------
//! `created_at TEXT NOT NULL` and `expires_at TEXT NOT NULL`: only the first is named
//! `created_at`, so only the first is a framework-managed stamp. `expires_at` is a plain
//! column that a create must supply (v1 computes it in SQL as
//! `datetime('now', '+30 days')`, `auth_session_service.py:36`); the framework never
//! touches it, and there is no `updated_at` column on this table for it to maintain.
//!
//! NOT THE FRAMEWORK'S SESSION TABLE
//! ---------------------------------
//! This is v1's own table, still live in v1 (`auth_session_service.py`, exercised by
//! `backend/tests/test_preflight_login.py`), and it is separate from the
//! `sessions` table the framework ships (`0001_01_01_000000_create_sessions_table.rs`).
//! Whether v2 keeps both is the auth pass's question — the migration file says so too,
//! and this model exists so that pass has a typed row to decide about. No `REFERENCES`
//! clause exists anywhere on this table, so it declares no relations.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "auth_sessions")]
pub struct AuthSession {
    /// SHA-256 hex of the session token. TEXT primary key, so a create supplies it.
    #[key]
    pub token: String,
    pub created_at: Timestamp,
    /// Supplied by the caller: v1's expiry is a policy number (+30 days), not a stamp.
    pub expires_at: Timestamp,
}
