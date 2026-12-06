//! `vault_config` — the vault's one-row key-material record
//! (`2026_12_02_000100_create_identity_tables.rs:51`, `backend/schema.sql:90`).
//!
//! THE KEY IS SUPPLIED, NOT ASSIGNED — DECISION, 6 Dec 2026
//! --------------------------------------------------------
//! `id INTEGER PRIMARY KEY CHECK (id = 1)`: an integer primary key with NO
//! `AUTOINCREMENT`. The framework cannot read the DDL, so it decides the key source
//! from the Rust type alone: every integer type is `KeySource::Database`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:290` and the `database_keys!` impls
//! at `:307`), which means a create that omits the id inserts without the column and
//! lets SQLite assign a rowid — `insert_row` only takes the supplied value when
//! `values` has one (`laravel-rust-database-0.2.0/src/model/create.rs:858`). On an empty
//! table the invented rowid happens to be 1, so the bug is invisible until a row is
//! deleted and the next create gets rowid 2 and dies on the CHECK. So every create of
//! this model MUST pass `id: 1`, exactly as v1's
//! `backend/services/vault_service.py:413` INSERT does;
//! `tests/pass_2_models.rs` asserts the stored key is the supplied 1.
//!
//! The `CHECK (id = 1)` is a CHECK — but it constrains the INTEGER key, not a TEXT
//! column, so it does NOT become a Rust enum. `#[derive(Enum)]` maps a Rust enum onto a
//! closed set of stored TEXT values; there is no set of values here, only one row. The
//! CHECK stays in the DDL, where it refuses a second row written by raw SQL, and
//! `tests/pass_2_models.rs` pins that.
//!
//! `kdf_algorithm` is `TEXT NOT NULL DEFAULT 'pbkdf2_sha256'` with no `CHECK`, so it
//! stays a `String`: v1 writes `pbkdf2_sha256` today and an `Enum` would be a
//! constraint the database does not have (see `super::thread` on the same rule).
//!
//! No `REFERENCES` clause exists on this table, and the model declares no relation;
//! `super::vault_secrets` rows belong to this one implicitly, by the DEK this row wraps.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "vault_config")]
pub struct VaultConfig {
    /// The singleton's fixed id. Caller-supplied and must be `1` — see the header.
    pub id: i64,
    pub kdf_salt: Vec<u8>,
    #[default]
    pub kdf_algorithm: String,
    #[default]
    pub kdf_iterations: i64,
    pub wrapped_dek: Vec<u8>,
    pub dek_nonce: Vec<u8>,
    /// Both nullable and with no `DEFAULT` in the DDL: v1 passes
    /// `datetime('now')` itself (`vault_service.py:413`). Both fields are present, so
    /// the framework stamps them on create and refreshes `updated_at` on update.
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
