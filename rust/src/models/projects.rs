//! `projects` — a person's thread labels (`2026_12_02_000100_create_identity_tables.rs:103`).
//! v1: `backend/models/project.py` (41 lines, 0 raw-SQL statements).
//!
//! THE SHORTEST MODEL IN THE CRATE, AND THE ONE COLLATION THAT MATTERS
//! -------------------------------------------------------------------
//! Three columns, no timestamps, no CHECK, no JSON. `name TEXT NOT NULL UNIQUE
//! COLLATE NOCASE` is the load-bearing part, and it lives entirely in the DDL: the
//! NOCASE collation is what stops one person holding "Work" and "work" as two labels, and
//! the UNIQUE index rides it, so the collision is the database's call rather than the
//! endpoint's (DDL comment, `2026_12_02_000100_create_identity_tables.rs:104-107`).
//! `#[model]` has no collation option, and needs none — the comparison happens in SQLite
//! either way.

use laravel::model::model;

#[model(table = "projects")]
pub struct Project {
    pub id: i64,
    /// `UNIQUE COLLATE NOCASE`, enforced by the DDL.
    pub name: String,
    pub colour: String,
}
