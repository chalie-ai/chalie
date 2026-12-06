//! `lists` — a named checklist container (`2026_12_02_000500_create_product_tables.rs:44`).
//! v1: `backend/models/list.py` (151 lines, 7 raw-SQL statements).
//!
//! TEXT PRIMARY KEY, SUPPLIED BY THE CALLER: `secrets.token_hex(4)` in
//! `List::save` (`list.py:47-60`) — `KeySource::Input`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:324`), so the macro requires `id` in
//! every `create!`.
//!
//! `list_type` is `TEXT NOT NULL DEFAULT 'checklist'` with NO `CHECK` — v1 takes the
//! value straight from the request DTO (`api/endpoints/lists.py:59`) — so it stays a
//! `String`, and `metadata` is a JSON object like `list_items`' and
//! `wrapper_tokens.metadata`: `db::Json` over a plain TEXT column.
//!
//! The only table in this tranche with BOTH managed timestamps: `created_at` and
//! `updated_at` are both `TEXT NOT NULL DEFAULT (datetime('now'))`, so the framework
//! stamps both on create and refreshes `updated_at` on every update. v1's `update_list`
//! does the same thing in SQL (`list.py:120-135`).

use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "lists")]
pub struct List {
    /// TEXT primary key: v1's `token_hex(4)`, and a create must supply it.
    pub id: String,
    pub name: String,
    #[default]
    pub list_type: String,
    /// JSON object in a TEXT column, default `'{}'`.
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
}
