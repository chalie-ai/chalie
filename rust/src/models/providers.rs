//! `providers` — one configured provider (`backend/schema.sql:132`,
//! `2026_12_02_000200_create_configuration_tables.rs:42`).
//!
//! `api_key` — THE COLUMN IS BLOB, v1 WRITES TEXT
//! ----------------------------------------------
//! The DDL says `api_key BLOB -- encrypted storage`, so the field is
//! `Option<Vec<u8>>`, the framework's binary type. What v1 actually puts in that
//! BLOB-affinity column is a base64 STRING:
//! `ProviderDbService._seal_api_key` returns
//! `base64.b64encode(vault.encrypt_str(value)).decode()`
//! (`backend/services/provider_db_service.py:51`), and `backend/models/provider.py:53`
//! annotates it `api_key: str | None`. A BLOB-affinity column stores whatever you bind,
//! so every live v1 row holds TEXT. That still reads back as bytes — sqlx borrows a
//! SQLite text value's bytes for a `Vec<u8>` decode — and
//! `tests/pass_2_models.rs` proves a v1-shaped base64 TEXT row decodes through this
//! model rather than assuming it. The point of keeping `Vec<u8>` and pinning the v1
//! shape in a test is that the alternative, typing it `String`, quietly contradicts the
//! DDL and then mangles any v2 row that really does bind bytes.
//!
//! NO ENUM ON `platform`
//! ---------------------
//! `platform TEXT NOT NULL` has no `CHECK`: v1's valid set (`openai`, `anthropic`,
//! `gemini`, `ollama`, `codex_cli`, …) lives in Python service code, and the DDL does
//! not enforce it. So it is a `String` here, on the same rule as
//! `threads.thinking_level` and `data_graph.kind` — an enum the database does not
//! enforce would reject rows v1 wrote. `settings`' `value_type` is the same case.
//!
//! `context_window` NULL means "ask the client" (`Gemini`/`Ollama` query their API,
//! `OpenAI` falls back to 128 000), which is why it is `Option<i64>` and not a defaulted
//! `i64`: there is no DEFAULT in the DDL to hang a `#[default]` on. The same reasoning
//! covers `dimensions` and `host`.
//!
//! IMPLIED KEYS, NOT RELATIONS
//! ---------------------------
//! `threads.provider_id` names `providers.id`, and `vault_secrets.scope_ref` may name
//! one too, but the schema has no `REFERENCES` clause in either direction — none of this
//! table's columns carries one, so no `#[belongs_to]`/`#[has_many]` is declared. Only
//! the 11 real `REFERENCES` clauses in the migrated schema may become framework
//! relations.
//!
//! `supports_vision INTEGER DEFAULT 0` is a nullable BOOLEAN flag, so `Option<bool>`
//! with `#[default]` — not an enum: no `CHECK`.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "providers")]
pub struct Provider {
    /// AUTOINCREMENT, so the database assigns it.
    pub id: i64,
    pub name: String,
    pub platform: String,
    pub model: String,
    pub host: Option<String>,
    /// `BLOB` in the DDL; v1 binds base64 text — see the header.
    pub api_key: Option<Vec<u8>>,
    pub dimensions: Option<i64>,
    #[default]
    pub timeout: Option<i64>,
    #[default]
    pub supports_vision: Option<bool>,
    pub context_window: Option<i64>,
    /// `DEFAULT (datetime('now'))`, nullable. No `#[default]`, matching
    /// `super::users`: `created_at`/`updated_at` are exempt from the required-column
    /// list (`laravel-rust-model-macros-0.2.0/src/model.rs:1049`), so a create may
    /// leave them out and the framework stamps both — they exist on this table.
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
