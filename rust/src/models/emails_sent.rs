//! `emails_sent` — the outgoing Message-ID ledger
//! (`2026_12_02_000500_create_product_tables.rs:84`).
//! v1: `backend/models/email_sent.py` (59 lines, 2 raw-SQL statements).
//!
//! THE COLUMN NAMES ARE THE WRONG WAY ROUND and are carried as they are: `key` holds the
//! RFC 5322 Message-ID and `value` holds the time it was sent
//! (`email_sent.py:1-13`). `key` is an ordinary column, not the model key — the key is
//! `id INTEGER PRIMARY KEY AUTOINCREMENT` — so `EmailSent::find(id)` addresses a row and
//! the lookup every caller actually wants is by the UNIQUE `key`
//! (`AppSetting::key` in `super::settings` is the same situation).
//!
//! `value` is `TEXT NOT NULL DEFAULT (datetime('now'))`: v1's `record` inserts `key` only
//! and lets the default fill the timestamp (`email_sent.py:39-45`), so it is a `Timestamp`
//! with `#[default]`, not a `String`. It is a plain column — the framework's stamp
//! machinery only knows `created_at`/`updated_at`, and this table has neither.
//!
//! v1's dedupe is `INSERT OR IGNORE` on that UNIQUE key. `#[model]` has no insert-or-
//! ignore; the pass that ports the SMTP send path needs `first_or_create` on `key` or a
//! raw statement, and that is reported rather than worked around here.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "emails_sent")]
pub struct EmailSent {
    pub id: i64,
    /// The Message-ID, UNIQUE. Not the model key.
    pub key: String,
    #[default]
    pub value: Timestamp,
}
