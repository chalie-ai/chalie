//! The models — pass 2 tranche 1: the eight tables the runtime touches first.
//!
//! Every model here spells `table = "..."` explicitly. The framework's default is
//! the struct's snake-case name made plural (`BlogPost` → `blog_posts`), and not one
//! of `transcript`, `policy`, `data_graph`, `memory_graph`, `voice_transcript` or
//! `transcript_files` is that shape: `Transcript` would become `transcripts`,
//! `Policy` would become `policies`. A wrong table name is invisible at compile
//! time and fails at run time as `no such table`, so the inference is switched off
//! for every model in this crate rather than per-case. `tests/pass_2_models.rs`
//! reads `M::META.table` back and diffs it against `sqlite_master`, so a typo is a
//! failing test rather than a production error.
//!
//! Column lists are `backend/schema.sql` verbatim — same names, same order, same
//! nullability (`NOT NULL` → a plain type, everything else → `Option<T>`), and a
//! column with a database default carries `#[default]` so `create!` may omit it.
//! Nothing is invented: `threads.summary`, `transcript.joined`,
//! `data_graph.valid_from` and the rest are carried even where nothing reads them
//! yet, because a model that drops a column cannot write it back later.
//!
//! WHAT IS DELIBERATELY NOT HERE
//! -----------------------------
//! No relations, no query helpers, no factories. `#[model]` plus
//! `#[belongs_to]`/`#[has_many]` already cover what v1's Python model classes do by
//! hand, so re-implementing any of it would be the debt §"minimal custom code" warns
//! about. They land with the pass that first needs to traverse them.

pub mod data_graph;
pub mod memory_graph;
pub mod policy;
pub mod thread;
pub mod transcript;
pub mod transcript_file;
pub mod users;
pub mod voice_transcript;

pub use data_graph::DataGraph;
pub use memory_graph::MemoryGraph;
pub use policy::{Policy, Setting};
pub use thread::Thread;
pub use transcript::Transcript;
pub use transcript_file::TranscriptFile;
pub use users::User;
pub use voice_transcript::VoiceTranscript;
