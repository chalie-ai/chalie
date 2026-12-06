//! `episodes` — the pre-memory-v3 narrative store (`2026_12_02_000400_create_memory_tables.rs:27`).
//! v1 has NO row-model for this table: `backend/models/` contains no `episode.py`.
//! Memory v3 replaced it with `memory_graph` + `memory_map`, and the only v1 statement
//! left against it is one read — `backend/models/transcript.py:447`, a `json_each` over
//! `transcript_ids` inside the GC sweep. `backend/models/model.py:57` still describes the
//! id shape ("str for TEXT-UUID PKs (episodes)"), which is how the row model was keyed
//! before it went.
//!
//! TEXT PRIMARY KEY, SO THE KEY IS CALLER-SUPPLIED
//! -----------------------------------------------
//! `id TEXT PRIMARY KEY` — v1 generated it application-side, so a `String` key is
//! `KeySource::Input` (`laravel-rust-database-0.2.0/src/model/mod.rs:324`) and every
//! create must name it; the macro requires it at compile time
//! (`laravel-rust-model-macros-0.2.0/src/model.rs:1064`). Not `uuid::Uuid`: v1's ids are
//! uuid4 hex, and the wrapper's own generated ids are version 7.
//!
//! `salience` STAYS AN INTEGER, `level`, `transcript_ids` AND `consolidated_from` GET THE
//! JSON THEY HOLD
//! -------------------------------------------------------------------------------------
//! `CHECK (salience BETWEEN 1 AND 10)` is a range, not a closed set of names, so it is
//! not an `Enum` — an enum over ten variants would be inventing a shape the database
//! never declared. `transcript_ids` is `DEFAULT '[]'` and v1 reads it with
//! `json_each` as integers (`transcript.py:442`), and `consolidated_from` is the same
//! shape over episode ids, so both are `db::Json`. `consolidated_into` is one bare id,
//! not an array, so it is a `String`.
//!
//! `deleted_at`, `last_accessed_at`, `last_relevant_at`, `tombstoned_at`,
//! `facts_extracted_at` and `indexed_at` are ordinary nullable columns: `#[model]` has no
//! soft-delete behaviour to hook, so `deleted_at` filters nothing on its own and the pass
//! that reads episodes must filter it explicitly.

use laravel::db;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "episodes")]
pub struct Episode {
    /// TEXT primary key: v1's uuid4 hex, and a create must supply it.
    pub id: String,
    pub gist: String,
    /// `CHECK (salience BETWEEN 1 AND 10)` — a range, not a closed set.
    pub salience: i64,
    pub channel: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub last_accessed_at: Option<Timestamp>,
    #[default]
    pub access_count: Option<i64>,
    pub deleted_at: Option<Timestamp>,
    /// JSON array of `transcript.id` values in a TEXT column, default `'[]'`.
    #[default]
    pub transcript_ids: Option<db::Json<Vec<i64>>>,
    pub transcript_id_start: Option<i64>,
    pub transcript_id_end: Option<i64>,
    /// JSON array of episode ids in a TEXT column, default `'[]'`.
    #[default]
    pub consolidated_from: Option<db::Json<Vec<String>>>,
    pub consolidated_into: Option<String>,
    #[default]
    pub retrieval_weight: Option<f64>,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub location_name: Option<String>,
    #[default]
    pub level: Option<i64>,
    pub last_relevant_at: Option<Timestamp>,
    pub tombstoned_at: Option<Timestamp>,
    pub facts_extracted_at: Option<Timestamp>,
    /// `DEFAULT NULL` is the same as having no default: it is left off `#[default]`.
    pub indexed_at: Option<Timestamp>,
}
