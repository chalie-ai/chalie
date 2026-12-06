//! `vault_secrets` — one sealed value per `(scope, scope_ref)`
//! (`2026_12_02_000100_create_identity_tables.rs:64`, `backend/schema.sql:101`).
//!
//! `encrypted_value` and `nonce` are `BLOB NOT NULL`: the AES-256-GCM ciphertext and
//! its nonce, straight out of `services/vault_service.py`. They are `Vec<u8>`, the
//! framework's binary field type (`docs/models.md`, "Defining fields": `Vec<u8>` →
//! Binary / BLOB), NOT `String` and NOT `db::Json` — this is not text and not JSON, and
//! either other type would mangle the bytes.
//!
//! `scope` and `scope_ref` are plain TEXT: `scope` names the kind of thing being sealed
//! and `scope_ref` names its row (e.g. a provider id). There is NO `REFERENCES` clause
//! on either column anywhere in the schema, so they are ordinary key columns and no
//! `#[belongs_to]` is declared — an invented relation would promise a constraint this
//! database does not have. `idx_vault_secrets_scope_ref` is what makes the pair a
//! lookup, not a constraint.
//!
//! `migrated_from_fernet INTEGER DEFAULT 0` is nullable, so `Option<bool>`, and carries
//! `#[default]` because the DDL has a default. It is a boolean flag, not a closed set:
//! no `CHECK`, so no `Enum`.
//!
//! ONLY `created_at` — this table has no `updated_at`, so the framework's
//! `updated_at` maintenance never applies to it; `tests/pass_2_models.rs` pins what
//! `create` does do.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "vault_secrets")]
pub struct VaultSecret {
    /// AUTOINCREMENT, so the database assigns it.
    pub id: i64,
    pub scope: String,
    pub scope_ref: String,
    pub encrypted_value: Vec<u8>,
    pub nonce: Vec<u8>,
    #[default]
    pub migrated_from_fernet: Option<bool>,
    /// Nullable, no `DEFAULT` in the DDL. No `updated_at` column exists.
    pub created_at: Option<Timestamp>,
}
