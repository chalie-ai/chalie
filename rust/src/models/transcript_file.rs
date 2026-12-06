//! `transcript_files` — the join between a turn's `transcript` row and the files
//! attached to it (`backend/schema.sql:545`).
//!
//! KEY SHAPE — DECISION, 6 Dec 2026
//! --------------------------------
//! v1 declares `PRIMARY KEY (transcript_id, path)`. laravel-rust 0.2.0 cannot model a
//! composite key: `key()` in `laravel-rust-model-macros-0.2.0/src/model.rs:1482` walks
//! the `#[key]` fields and refuses a second one at compile time ("a model has one key;
//! mark only one field `#[key]`"). Keying the model on SQLite's implicit `rowid`
//! instead compiles but fails at runtime with `no column found for name: rowid`, so
//! there is no workaround that keeps the v1 DDL unchanged.
//!
//! The rule applied: keep the table only if it is actually in use, and if so give it a
//! surrogate id. It is in use on both halves of the attachment path —
//!
//! - write: `backend/controllers/message_processor.py:820` links an uploaded file's
//!   relpath to the input row via `TranscriptFile(transcript_id = …, path = …).link()`
//! - read: `backend/services/turn_serializer_service.py:106,119` selects
//!   `(transcript_id, path)` so uploaded files re-render as attachments; also
//!   `backend/api/actions/files/preview.py:7` and `backend/api/endpoints/threads.py:283`
//!
//! So the migration adds `id INTEGER PRIMARY KEY AUTOINCREMENT` and keeps
//! `(transcript_id, path)` as a `UNIQUE` constraint — same uniqueness, the same
//! insert-or-ignore behaviour on re-link, and the same index prefix for lookups by
//! `transcript_id`. The id is only how this model addresses a row; real lookups go
//! through `TranscriptFile::query().filter(...)` on the two business columns.

use laravel::model::model;

#[model(table = "transcript_files")]
pub struct TranscriptFile {
    /// Surrogate key. The table's business key is `(transcript_id, path)`, which
    /// `#[model]` cannot express, so that pair is a `UNIQUE` constraint in the DDL
    /// and this id is what `find`/`update`/`delete` address.
    #[key]
    pub id: i64,
    pub transcript_id: i64,
    pub path: String,
}
