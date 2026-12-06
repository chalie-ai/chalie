//! The models — pass 2 tranches 1, 2 and 3: all thirty-four of the runtime's tables.
//!
//! Every model here spells `table = "..."` explicitly. The framework's default is
//! the struct's snake-case name made plural (`BlogPost` → `blog_posts`), and not one
//! of `transcript`, `policy`, `data_graph`, `memory_graph`, `voice_transcript`,
//! `transcript_files`, `vault_config`, `wrapper_tokens` or `mcp_client_servers` is that
//! shape: `Transcript` would become `transcripts`, `Policy` would become `policies`,
//! `AppSetting` would become `app_settings`. Tranche 3 keeps the rule on different
//! grounds: most of its eighteen tables DO match their struct's plural (`agents`,
//! `compactions`, `episodes`, `lists`, `list_items`, `plan_tasks`, `projects`,
//! `scheduled_items`, `tool_calls`, `turn_executions`, `data_graph_edges`), and seven do
//! not: `llm_call_log`, `memory_map`, `message_queue`, `policy_blocked_log`,
//! `transcript_thinking` and `user_synthesis` would each be pluralised into a name the
//! schema has never had, and `emails_sent`'s last word is not a noun. Deciding that case
//! by case is how a wrong table name survives review, so the inference stays switched off
//! crate-wide. A wrong table name is invisible at compile time and fails at run time as
//! `no such table`, so `tests/pass_2_models.rs` reads `M::META.table` back and diffs it
//! against `sqlite_master`: a typo is a failing test rather than a production error.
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
//! WHAT THE THIRD TRANCHE ADDED, AND WHERE ITS DECISIONS LIVE
//! ---------------------------------------------------------
//! `agents`, `compactions`, `data_graph_edges`, `emails_sent`, `episodes`, `list_items`,
//! `lists`, `llm_call_log`, `memory_map`, `message_queue`, `plan_tasks`,
//! `policy_blocked_log`, `projects`, `scheduled_items`, `tool_calls`,
//! `transcript_thinking`, `turn_executions` and `user_synthesis`, taking the census from
//! sixteen tables to thirty-four. Five things are load-bearing across them and are
//! argued in the individual files rather than here:
//!
//! * **Key source.** Three `String` keys — `episodes.id`, `lists.id`, `list_items.id` —
//!   are `KeySource::Input` (`laravel-rust-database-0.2.0/src/model/mod.rs:324`), so the
//!   macro requires each at compile time. `agents` is the crate's first INTEGER key that
//!   is not called `id`: `#[key]` names it, and it is still `KeySource::Database`, so a
//!   create may omit it. `llm_call_log.id` is `INTEGER PRIMARY KEY` with no
//!   `AUTOINCREMENT` — same key source, but a deleted newest row frees its id for reuse.
//! * **Enums, and there are now four.** `agents.status`, `plan_tasks.status`,
//!   `tool_calls.state` and `turn_executions.state` are the only closed-set `CHECK`s in
//!   these eighteen tables, so `policy.setting` is no longer the crate's only
//!   `#[derive(Enum)]`. They are named after their table and not their column: two of
//!   these tables call the column `status` and two call it `state`, and four `Status`es
//!   and `State`s re-exported from this module would be ambiguity errors — the collision
//!   `super::settings` documents for `Setting` again, resolved before it happens.
//!   `episodes.salience`'s `CHECK (salience BETWEEN 1 AND 10)` is a RANGE and not a set
//!   of names, so it stays an `i64`; `edge_type`, `list_type`, `role`, `origin`,
//!   `stop_reason` and both `type` columns have no CHECK at all and stay `String`.
//! * **JSON where the column holds JSON, and nowhere it does not.** `db::Json` on
//!   `episodes.transcript_ids`/`consolidated_from`, `lists.metadata`,
//!   `list_items.metadata`, `memory_map.derived_from`/`sourced_from`,
//!   `message_queue.files`/`origin`, `tool_calls.params`. NOT `db::Json`, each with its
//!   reason in its own file: `memory_map.cues` (v1 writes `", ".join(…)` and the default
//!   is `''`), `tool_calls.result` and `.summary` (default `''`),
//!   `policy_blocked_log.params_json` (never written by v1 at all) and `emails_sent.value`
//!   (a datetime string). The decode caveat from tranche 1 stands: a row holding `''` in
//!   a JSON column is a QUERY error, not a `None`, and `tests/pass_2_models.rs` pins it.
//! * **Two frameworks gaps, reported and not worked around.** `user_synthesis.version`
//!   is `NOT NULL` with no default and v1 computes it inside an INSERT…SELECT of
//!   `MAX(version)+1`, which `create!` cannot express; and `emails_sent`'s idempotence in
//!   v1 is `INSERT OR IGNORE` on the UNIQUE `key`, which the framework has no equivalent
//!   of. Both are in their files. `data_graph_edges`, `plan_tasks` and `projects` also
//!   carry composite or collated UNIQUE constraints that `#[model]` cannot name and does
//!   not need to — they ride the DDL, as `super::transcript_file` explains.
//!
//! WHAT IS STILL DELIBERATELY NOT HERE
//! -----------------------------------
//! No relations, no query helpers, no factories. `#[model]` plus
//! `#[belongs_to]`/`#[has_many]` already cover what v1's Python model classes do by
//! hand, so re-implementing any of it would be the debt §"minimal custom code" warns
//! about. They land with the pass that first needs to traverse them. And the schema
//! constrains that: of the 35 migrated tables only 11 `REFERENCES` clauses exist, none
//! of them on these eight, so every relation between these tables and the rest of the
//! schema is implied and stays a plain key column.

pub mod agents;
pub mod auth_sessions;
pub mod compactions;
pub mod data_graph;
pub mod data_graph_edges;
pub mod emails_sent;
pub mod episodes;
pub mod list_items;
pub mod lists;
pub mod llm_call_log;
pub mod mcp_client_servers;
pub mod memory_graph;
pub mod memory_map;
pub mod message_queue;
pub mod plan_tasks;
pub mod policy;
pub mod policy_blocked_log;
pub mod projects;
pub mod providers;
pub mod scheduled_items;
pub mod settings;
pub mod thread;
pub mod tool_calls;
pub mod tool_configs;
pub mod transcript;
pub mod transcript_file;
pub mod transcript_thinking;
pub mod turn_executions;
pub mod user_synthesis;
pub mod users;
pub mod vault_config;
pub mod vault_secrets;
pub mod voice_transcript;
pub mod wrapper_tokens;

pub use agents::{Agent, AgentStatus};
pub use auth_sessions::AuthSession;
pub use compactions::Compaction;
pub use data_graph::DataGraph;
pub use data_graph_edges::DataGraphEdge;
pub use emails_sent::EmailSent;
pub use episodes::Episode;
pub use list_items::ListItem;
pub use lists::List;
pub use llm_call_log::LlmCallLog;
pub use mcp_client_servers::McpClientServer;
pub use memory_graph::MemoryGraph;
pub use memory_map::MemoryMap;
pub use message_queue::MessageQueue;
pub use plan_tasks::{PlanTask, PlanTaskStatus};
pub use policy::{Policy, Setting};
pub use policy_blocked_log::PolicyBlockedLog;
pub use projects::Project;
pub use providers::Provider;
pub use scheduled_items::ScheduledItem;
pub use settings::AppSetting;
pub use thread::Thread;
pub use tool_calls::{ToolCall, ToolCallState};
pub use tool_configs::ToolConfig;
pub use transcript::Transcript;
pub use transcript_file::TranscriptFile;
pub use transcript_thinking::TranscriptThinking;
pub use turn_executions::{TurnExecution, TurnExecutionState};
pub use user_synthesis::UserSynthesis;
pub use users::User;
pub use vault_config::VaultConfig;
pub use vault_secrets::VaultSecret;
pub use voice_transcript::VoiceTranscript;
pub use wrapper_tokens::WrapperToken;
