//! `settings` — one opaque key/value pair, optionally vault-sealed
//! (`2026_12_02_000200_create_configuration_tables.rs:74`, `backend/schema.sql:153`).
//!
//! NAME, AND WHY IT IS NOT `Setting`
//! ---------------------------------
//! v1's Python model IS called `Setting` (`backend/models/setting.py`), but that name
//! is taken in this module tree: `super::policy` exports the `policy.setting` enum
//! `Setting` (allow/ask/deny/internal), and both are re-exported from `models::mod`.
//! Two `Setting`s in one namespace is an ambiguity error at the re-export, so the row
//! model is `AppSetting` and `Setting` stays the policy enum. The difference is worth
//! keeping visible rather than papering over: a `settings` row and a policy setting are
//! different things that v1 happened to spell the same.
//!
//! NO ENUM ON `value_type`
//! -----------------------
//! `value_type TEXT DEFAULT 'string'` has no `CHECK` in the DDL. v1 writes `"string"`,
//! `"int"` and `"boolean"` (`backend/models/setting.py:98`, `:139`) and the column is
//! free text everywhere else, so it stays a `String`: an `Enum` here would reject rows
//! v1 accepted and wrote. Only a column whose DDL carries a `CHECK` becomes a Rust enum
//! — see `super::policy`.
//!
//! `value` AND `encrypted_value` ARE NOT JSON
//! ------------------------------------------
//! Sensitive settings ride in `encrypted_value BLOB` as base64 of the vault's AES-GCM
//! blob (`backend/models/setting.py`, `set`/`get_value` around `services/vault_service`),
//! non-sensitive ones in `value TEXT` as plain text — `'true'`/`'false'` for booleans
//! (`Setting.set_bool`), an id for `selected_provider_id`. Neither column is JSON, so
//! `value` is `Option<String>` and `encrypted_value` is `Option<Vec<u8>>`; `db::Json`
//! would fail to decode every row v1 wrote.
//!
//! `key` IS THE IDENTITY CALLERS USE, BUT IT IS NOT THE MODEL KEY
//! --------------------------------------------------------------
//! `key TEXT UNIQUE NOT NULL` is a UNIQUE column, not a PRIMARY KEY; the key is
//! `id INTEGER PRIMARY KEY AUTOINCREMENT`. So `AppSetting::find(id)` works and a lookup
//! by key is a query (`AppSetting::query().filter(AppSetting::key.eq(…))`), exactly as
//! v1's `get_value`/`set` do it. There is no `REFERENCES` clause on this table, so no
//! `#[belongs_to]`: `selected_provider_id` names a `providers.id`, but the schema never
//! declared that FK and this model does not invent one.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "settings")]
pub struct AppSetting {
    /// AUTOINCREMENT, so the database assigns it.
    pub id: i64,
    pub key: String,
    pub value: Option<String>,
    #[default]
    pub value_type: String,
    pub description: Option<String>,
    #[default]
    pub is_sensitive: bool,
    /// `BLOB`, NULL for a non-sensitive setting.
    pub encrypted_value: Option<Vec<u8>>,
    /// `DEFAULT (datetime('now'))` and nullable, so `Option`. The framework stamps
    /// `created_at` and `updated_at` on create because both columns exist here.
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
