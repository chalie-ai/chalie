//! The models — pass 2 tranches 1 and 2: the sixteen tables the runtime touches first.
//!
//! Every model here spells `table = "..."` explicitly. The framework's default is
//! the struct's snake-case name made plural (`BlogPost` → `blog_posts`), and not one
//! of `transcript`, `policy`, `data_graph`, `memory_graph`, `voice_transcript`,
//! `transcript_files`, `vault_config`, `wrapper_tokens` or `mcp_client_servers` is that
//! shape: `Transcript` would become `transcripts`, `Policy` would become `policies`,
//! `AppSetting` would become `app_settings`. A wrong table name is invisible at compile
//! time and fails at run time as `no such table`, so the inference is switched off
//! for every model in this crate rather than per-case. `tests/pass_2_models.rs` reads
//! `M::META.table` back and diffs it against `sqlite_master`, so a typo is a failing
//! test rather than a production error.
//!
//! Column lists are `backend/schema.sql` verbatim — same names, same order, same
//! nullability (`NOT NULL` → a plain type, everything else → `Option<T>`), and a
//! column with a database default carries `#[default]` so `create!` may omit it.
//! Nothing is invented: `threads.summary`, `transcript.joined`,
//! `data_graph.valid_from` and the rest are carried even where nothing reads them
//! yet, because a model that drops a column cannot write it back later.
//!
//! WHAT THE SECOND TRANCHE ADDED, AND WHERE ITS DECISIONS LIVE
//! -----------------------------------------------------------
//! `settings`, `vault_config`, `vault_secrets`, `wrapper_tokens`, `auth_sessions`,
//! `providers`, `tool_configs` and `mcp_client_servers`. Three things are load-bearing
//! across all eight and are argued in the individual files rather than here:
//!
//! * **Key source.** An integer key is `KeySource::Database` whatever the DDL says
//!   (`laravel-rust-database-0.2.0/src/model/mod.rs:307`), so `vault_config.id` —
//!   `INTEGER PRIMARY KEY CHECK (id = 1)`, no AUTOINCREMENT — must be supplied by every
//!   create or SQLite invents a rowid that the CHECK then rejects. A `String` key is
//!   `KeySource::Input` (`:324`) and the macro requires it at compile time
//!   (`laravel-rust-model-macros-0.2.0/src/model.rs:1064`), which covers
//!   `auth_sessions.token`, `tool_configs.id`, `wrapper_tokens.id` and
//!   `mcp_client_servers.id`.
//! * **Enums only where the database has a `CHECK`.** None of these eight tables has a
//!   closed-set `CHECK` on a TEXT column — the only `CHECK` among them is
//!   `vault_config CHECK (id = 1)`, on the INTEGER key — so `platform`, `value_type`,
//!   `kdf_algorithm` and every other TEXT code stay `String`. `policy.setting` remains
//!   the crate's only `#[derive(Enum)]`.
//! * **Name collision, resolved.** v1's settings row model is called `Setting`; that
//!   name is taken by `policy::Setting` (allow/ask/deny/internal), so the row model is
//!   `AppSetting` and the re-exports below stay unambiguous.
//!
//! WHAT IS DELIBERATELY NOT HERE
//! -----------------------------
//! No relations, no query helpers, no factories. `#[model]` plus
//! `#[belongs_to]`/`#[has_many]` already cover what v1's Python model classes do by
//! hand, so re-implementing any of it would be the debt §"minimal custom code" warns
//! about. They land with the pass that first needs to traverse them. And the schema
//! constrains that: of the 35 migrated tables only 11 `REFERENCES` clauses exist, none
//! of them on these eight, so every relation between these tables and the rest of the
//! schema is implied and stays a plain key column.

pub mod auth_sessions;
pub mod data_graph;
pub mod mcp_client_servers;
pub mod memory_graph;
pub mod policy;
pub mod providers;
pub mod settings;
pub mod thread;
pub mod tool_configs;
pub mod transcript;
pub mod transcript_file;
pub mod users;
pub mod vault_config;
pub mod vault_secrets;
pub mod voice_transcript;
pub mod wrapper_tokens;

pub use auth_sessions::AuthSession;
pub use data_graph::DataGraph;
pub use mcp_client_servers::McpClientServer;
pub use memory_graph::MemoryGraph;
pub use policy::{Policy, Setting};
pub use providers::Provider;
pub use settings::AppSetting;
pub use thread::Thread;
pub use tool_configs::ToolConfig;
pub use transcript::Transcript;
pub use transcript_file::TranscriptFile;
pub use users::User;
pub use vault_config::VaultConfig;
pub use vault_secrets::VaultSecret;
pub use voice_transcript::VoiceTranscript;
pub use wrapper_tokens::WrapperToken;
