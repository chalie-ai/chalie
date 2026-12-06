//! `transcript_thinking` — a turn's reasoning trace
//! (`2026_12_02_000300_create_conversation_tables.rs:212`).
//! v1: `backend/models/transcript_thinking.py` (102 lines, 2 raw-SQL statements).
//!
//! NO TIMESTAMP COLUMNS AT ALL — the row's moment is its parent input row's
//! `transcript.created_at`, which is why v1's reads join rather than sort
//! (`transcript_thinking.py:60-80`). Every column is `NOT NULL`: an empty trace is an
//! empty string, and a zero duration is a real zero, not a missing value. Nothing here is
//! JSON (`thinking_trace` is the raw text the provider returned) and nothing has a
//! `CHECK`, so there is nothing to enum or codec.

use laravel::model::model;

#[model(table = "transcript_thinking")]
pub struct TranscriptThinking {
    pub id: i64,
    pub transcript_id: i64,
    pub thinking_trace: String,
    pub duration_ms: i64,
    pub tokens: i64,
}
