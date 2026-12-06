//! `policy_blocked_log` — one denied action (`2026_12_02_000200_create_configuration_tables.rs:119`).
//! v1: `backend/models/policy_blocked_log.py` (80 lines, 4 raw-SQL statements).
//!
//! `params_json` IS NOT TYPED JSON, AND NOTHING WRITES IT
//! ------------------------------------------------------
//! `params_json TEXT` is nullable with NO default, and `PolicyBlockedLog.log_blocked`
//! never passes it (`policy_blocked_log.py:48-59`) — so in every row v1 wrote the column is
//! NULL, and the one caller that ever reads a call's params parses them out of
//! `tool_calls.params` instead (`abilities/_read_guard.py:146`). `Option<db::Json<…>>`
//! would read those NULLs back correctly, but it would also make the column a promise v1
//! never kept about a shape v1 never fixed. It stays `Option<String>`; the pass that starts
//! writing it decides the codec then. `super::tool_calls` is the opposite case —
//! `params` has a `'{}'` default and is always `json.dumps`-ed, so it is `db::Json`.
//!
//! `created_at` IS NOT NULL WITH NO DEFAULT
//! ---------------------------------------
//! Unusual among these tables: v1 makes the CALLER supply the instant so it matches the
//! transaction boundary (`policy_blocked_log.py:47`), and it is still named `created_at`,
//! so the framework stamps one when a create does not. `#[default]` is therefore absent in
//! both directions — nothing in the DDL defaults it, and the framework covers the case.
//!
//! `policy()` in v1 derives the parent row from `(action_id, context)` with no
//! `REFERENCES` clause (`policy_blocked_log.py:66-77`), so no relation is declared here.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "policy_blocked_log")]
pub struct PolicyBlockedLog {
    pub id: i64,
    pub action_id: String,
    pub context: String,
    pub reason: String,
    /// Nullable, no default, and v1 never writes it — see the header for why this is not
    /// `db::Json`.
    pub params_json: Option<String>,
    pub created_at: Timestamp,
}
