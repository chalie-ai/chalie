//! `user_synthesis` — one immutable version of the user's running profile
//! (`2026_12_02_000400_create_memory_tables.rs:79`).
//! v1: `backend/models/user_synthesis.py` (54 lines, 2 raw-SQL statements).
//!
//! `version` IS NOT NULL WITH NO DEFAULT, AND v1 COMPUTES IT IN SQL
//! ----------------------------------------------------------------
//! `UserSynthesisRow::write` never passes a version: it runs
//! `INSERT INTO user_synthesis (version, content) SELECT COALESCE(MAX(version), 0) + 1, ? FROM
//! user_synthesis` (`user_synthesis.py:47-52`) so two concurrent saves cannot collide on
//! one number, with no read-then-write in Python. `#[model]`'s `create!` has no
//! insert-select and no way to reference another row's aggregate, so a v2 create must
//! supply `version` itself — which means the atomicity v1 got from the database is a
//! FRAMEWORK GAP, not a modelling choice. The pass that ports the synthesis writer needs
//! either a raw statement or a transaction that re-reads `max(version)`; that is reported
//! rather than papered over here.
//!
//! Append-only: the latest row is the highest `id` (`user_synthesis.py:31-36`), and nothing
//! updates one. `created_at` is the only timestamp, and the DDL default fires on insert.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "user_synthesis")]
pub struct UserSynthesis {
    pub id: i64,
    /// No DDL default — a create must compute it. See the header.
    pub version: i64,
    pub content: String,
    pub created_at: Timestamp,
}
