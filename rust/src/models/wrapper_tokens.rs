//! `wrapper_tokens` — one wrapper-auth bearer token
//! (`2026_12_02_000100_create_identity_tables.rs:84`, `backend/schema.sql:317`).
//!
//! TEXT PRIMARY KEY, SO THE KEY IS CALLER-SUPPLIED
//! -----------------------------------------------
//! `id TEXT PRIMARY KEY` — v1 generates it as `str(uuid.uuid4())`
//! (`backend/services/wrapper_auth_service.py:46`). A `String` key is
//! `KeySource::Input` (`laravel-rust-database-0.2.0/src/model/mod.rs:324`), so `create`
//! must set it and the macro says so twice: at compile time
//! (`laravel-rust-model-macros-0.2.0/src/model.rs:1064` adds the key to the `create!`
//! required list when its type is `String`) and at run time
//! (`laravel-rust-database-0.2.0/src/model/create.rs:894`). It is deliberately NOT
//! `uuid::Uuid`: that would make the framework generate a version-7 UUID, which is a
//! different value shape from the v4 UUIDs already in every live row, and the column is
//! TEXT either way.
//!
//! `metadata` IS JSON
//! ------------------
//! `metadata TEXT NOT NULL DEFAULT '{}'`, and v1 writes `json.dumps(metadata)`
//! (`wrapper_auth_service.py:61`) and reads it back through `parse_json_column`
//! (`:178`). The DDL default is the empty JSON object, so `db::Json<…>` round-trips it
//! over a plain TEXT column (probe 3, `tests/pass_2_models.rs`). The map's VALUES are
//! `dict[str, object]` in v1 — the shape is not fixed by anything — so the value type is
//! `serde_json::Value`, not an invented struct. A `BTreeMap` rather than a `HashMap`
//! only so the stored text is byte-stable and assertable.
//!
//! The JSON catch still applies: a row whose `metadata` is not valid JSON (v1 read it
//! defensively with a try/except, `wrapper_auth_service.py:178`) fails to DECODE as a
//! query error, not as `None`.
//!
//! `token_hash` and `wrapper_id` are UNIQUE TEXT, not key columns and not relations:
//! this table has no `REFERENCES` clause, so nothing is declared as a framework
//! relation. `revoked_at` and `last_seen_at` are ordinary nullable timestamps, not
//! `created_at`/`updated_at`, so the framework leaves them alone; `revoked_at` is what
//! the partial index `idx_wrapper_tokens_hash … WHERE revoked_at IS NULL` filters on,
//! and a Rust `Option<Timestamp>` is exactly "IS NULL or not".

use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "wrapper_tokens")]
pub struct WrapperToken {
    /// TEXT primary key: v1's UUIDv4, and a create must supply it.
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub wrapper_id: String,
    /// JSON object in a TEXT column, default `'{}'`.
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    pub last_seen_at: Option<Timestamp>,
    /// `NOT NULL`, and v1 passes an ISO-8601 string itself; the framework fills it when
    /// a create does not. No `updated_at` column exists on this table.
    pub created_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
}
