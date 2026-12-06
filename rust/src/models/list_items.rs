//! `list_items` — one entry inside a `lists` row
//! (`2026_12_02_000500_create_product_tables.rs:66`).
//! v1: `backend/models/list_item.py` (194 lines, 11 raw-SQL statements).
//!
//! TEXT PRIMARY KEY, SUPPLIED BY THE CALLER: v1 generates it as
//! `secrets.token_hex(4)` inside `ListItem::save` (`list_item.py:41-56`), so a `String`
//! key is `KeySource::Input` and every create names it. The id is 8 hex chars, not a
//! UUID, so it stays a `String` for exactly that reason.
//!
//! `checked` is `INTEGER NOT NULL DEFAULT 0` with a `-- BOOLEAN` comment in the DDL and
//! no `CHECK`, so it is a `bool` and not an `Enum`. `metadata` is
//! `TEXT NOT NULL DEFAULT '{}'` — a JSON object, `db::Json` over a plain TEXT column, the
//! same call as `wrapper_tokens.metadata`. v1 never populates either metadata column from
//! Python (`list_item.py` writes only `checked`/`position`/`content`), so the DDL default
//! is the only value either has ever held. `removed_at` is a nullable timestamp, not the
//! framework's `updated_at`, so nothing stamps it.
//!
//! `added_at` is NOT a managed timestamp — the framework only recognises `created_at` and
//! `updated_at` (`model-macros/model.rs:285`) — so it needs `#[default]` for the DDL
//! default to be usable, and v1's own inserts name it.

use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "list_items")]
pub struct ListItem {
    /// TEXT primary key: v1's `token_hex(4)`, and a create must supply it.
    pub id: String,
    pub list_id: String,
    pub content: String,
    #[default]
    pub checked: bool,
    #[default]
    pub position: i64,
    /// JSON object in a TEXT column, default `'{}'`.
    #[default]
    pub metadata: db::Json<BTreeMap<String, serde_json::Value>>,
    #[default]
    pub added_at: Timestamp,
    pub updated_at: Timestamp,
    pub removed_at: Option<Timestamp>,
}
