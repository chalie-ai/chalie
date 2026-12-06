//! `voice_transcript` — the audio sidecar of one transcript row
//! (`backend/schema.sql:553`).
//!
//! PROBE RESULT: a non-`id` primary key WORKS.
//! -------------------------------------------
//! The table has no `id` column at all — `transcript_id` is `PRIMARY KEY`, and it is
//! the foreign key to `transcript.id` with `ON DELETE CASCADE`. `#[key]` on the field
//! is the documented override and it compiles: without it the macro reports
//!
//! ```text
//! a model needs a key: add an `id` field, or mark the key field `#[key]`
//! ```
//!
//! The one behaviour to know: an integer key is `KeySource::Database`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:305`), so a create that does not set
//! it lets the database assign a rowid. That would silently invent a transcript id, so
//! every create of this model MUST pass `transcript_id` — `create.rs:859` then takes
//! the supplied value instead of `insert_get_id`, and `tests/pass_2_models.rs` asserts
//! the stored key is exactly the transcript's id.

use laravel::model::model;

#[model(table = "voice_transcript")]
pub struct VoiceTranscript {
    /// Both the primary key and the foreign key. Must be set on create.
    #[key]
    pub transcript_id: i64,
    pub file_path: Option<String>,
}
