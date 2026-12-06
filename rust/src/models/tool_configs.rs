//! `tool_configs` — one per-tool configuration value (`backend/schema.sql:117`,
//! `2026_12_02_000200_create_configuration_tables.rs:26`).
//!
//! THE KEY SHAPE — THIS ONE IS MODELABLE, UNLIKE `transcript_files`
//! ---------------------------------------------------------------
//! The table's natural identifier is the `(tool_name, config_key)` pair, but v1 did NOT
//! make that pair the PRIMARY KEY: it declared `id TEXT PRIMARY KEY` plus
//! `UNIQUE(tool_name, config_key)` (`backend/models/tool_config.py`'s `set` upserts
//! `ON CONFLICT(tool_name, config_key)`). So there is a single-column key and
//! `#[model]` can name it — no surrogate-id decision like the one
//! `super::transcript_file` documents, and no composite key to refuse
//! (`laravel-rust-model-macros-0.2.0/src/model.rs:1487`: "a model has one key").
//!
//! `id` is a `String`, hence `KeySource::Input`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:324`): a create must supply it, and it
//! is opaque — v1 generates `secrets.token_hex(8)` (`tool_config.py`, `set`). Lookups go
//! by the unique pair through the query builder, as v1's `get_value`/`set` do.
//!
//! `config_value` is NOT JSON
//! --------------------------
//! It is `TEXT NOT NULL` holding either a plain string or, for a credential written by
//! `set_encrypted`, base64 of the vault's AES-GCM blob (`tool_config.py:78`,
//! `base64.b64encode(vault.encrypt_str(value)).decode()`). `mcp_client_servers.headers`
//! and `wrapper_tokens.metadata` are JSON and are typed `db::Json`; this column is not,
//! and typing it JSON would make every credential row a query error. Plain `String`, and
//! the vault/crypto stays where v1 put it — in the model's own verbs, a later pass.
//!
//! No `REFERENCES` clause anywhere: `tool_name` names a tool by name, not by id, and the
//! schema says nothing about it, so it is a plain key column with no relation declared.
//! `created_at` and `updated_at` are both `TEXT DEFAULT (datetime('now'))` and both
//! nullable, so the framework maintains them; v1's upsert refreshes `updated_at` in SQL,
//! which is exactly what `update` does here.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "tool_configs")]
pub struct ToolConfig {
    /// Opaque TEXT primary key (`secrets.token_hex(8)` in v1); a create supplies it.
    pub id: String,
    pub tool_name: String,
    pub config_key: String,
    pub config_value: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
