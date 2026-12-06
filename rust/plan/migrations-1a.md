SOURCE: database.md §6.2 (the initial migration set) and §6.3 (schema-builder gaps that force raw SQL) — moved verbatim out of database.md on 5 Dec, which now carries a pointer here. Migration file names, timestamps and SQL strings are untouched.
LOAD-WITH: database.md (engine, skeleton, pass 1A goal), spike-0a.md, spike-0a-alter-safekeep.md, memory-search.md, corrections.md, corrections-reversed.md
## Initial migration set (§6.2) — one file per concern, flat directory; `migrations!` does **not** scan subdirectories
| file | contents |
|---|---|
| `0001_01_01_000000_create_sessions_table.rs` | `laravel::session::table!()` — replaces `auth_sessions` |
| `0001_01_01_000001_create_cache_table.rs` | `laravel::cache::tables!()` — `cache`, `cache_locks` |
| `0001_01_01_000002_create_jobs_table.rs` | `laravel::queue::tables!()` — `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs` |
| `2026_12_02_000100_create_identity_tables.rs` | `users` (from `master_account`, with `password` + `remember_token`), `vault_config`, `vault_secrets`, `wrapper_tokens`, `projects` |
| `2026_12_02_000200_create_configuration_tables.rs` | `settings`, `providers`, `tool_configs`, `mcp_client_servers`, `policy`, `policy_blocked_log` |
| `2026_12_02_000300_create_conversation_tables.rs` | `threads`, `transcript`, `transcript_files`, `transcript_thinking`, `voice_transcript`, `tool_calls`, `compactions`, `turn_executions`, `message_queue`, `agents`, `plan_tasks` |
| `2026_12_02_000400_create_memory_tables.rs` | `episodes`, `data_graph`, `data_graph_edges`, `memory_graph`, `memory_map`, `user_synthesis` |
| `2026_12_02_000500_create_product_tables.rs` | `scheduled_items`, `lists`, `list_items`, `emails_sent`, `llm_call_log` |
| `2026_12_02_000600_create_search_tables.rs` | the FTS5 virtual tables and `vec0` companions as raw SQL — **2 FTS5 + 4 vec0 after decision 20**, not 3 and 6 → memory-search.md. The old "must run outside the migration transaction" requirement is **withdrawn by §15.2** → spike-0a.md; the non-transactional `&AnyConnection` shape stays available, chosen per migration by function signature, not by config |
| `2026_12_02_000700_seed_settings.rs` | the four `INSERT OR IGNORE` settings rows — as a `#[seeder]`, not a migration |
- **Dropped outright:** `auth_sessions`, `schema_version`, `database_lineage`, `schema_migrations`.
- **Kept, contrary to the first draft:** the FTS5 and `vec0` companions survive — option B has no native substitute; they are part of the schema Laravel must create and the single biggest reason the initial migration cannot be pure schema-builder DSL.
- Also outstanding for this file: `mcp_tools` is missing from the §6.2 list (it lives in its own `mcp_tools.sqlite`) → security-mcp.md; `policy` seed drift → decisions.md #23; deleted vector lanes → memory-search.md.

## Schema-builder gaps that force raw SQL (§6.3) — one engine, so no `match tx.driver()` anywhere; each gap is one SQLite statement via `tx.query(raw)`
1. **Virtual tables — the biggest gap.** FTS5 and `vec0` are not expressible in the builder at all. On laravel-rust 0.2.0 both are created inside the migration transaction cleanly (the older "SQLite will not create them inside a transaction" claim is withdrawn → spike-0a.md). Preserve the `content=` external-content FTS setup and the `rowid` join discipline: `vec0` companions key on the source rowid, so every integer-PK table they hang off must keep `INTEGER PRIMARY KEY` and must never be migrated to a uuid key.
2. **Partial indexes** — no `WHERE` on an index in the builder. Chalie has **at least seven**: `idx_episodes_channel`/`_composite`/`_apex`/`_consolidated_into` (`WHERE deleted_at IS NULL` variants), `idx_lists_active`, `idx_list_items_active`, `idx_wrapper_tokens_hash` (`WHERE revoked_at IS NULL`), `idx_turn_executions_open` (`WHERE ended_at IS NULL`), `idx_data_graph_active`/`_live`. SQLite supports them natively → raw SQL.
3. **Case-insensitive unique names** — `projects.name UNIQUE COLLATE NOCASE`, `idx_lists_name_unique ON lists(name COLLATE NOCASE) WHERE deleted_at IS NULL`. Carry verbatim; `COLLATE NOCASE` is SQLite-native, so option B makes this gap disappear.
4. **`CHECK (… IN (…))` state machines** — `tool_calls.state`, `plan_tasks.status`, `agents.status`, `turn_executions.state`, `policy.setting`, `episodes.salience BETWEEN 1 AND 10`. Keep `string` plus a raw `CHECK`, enforce in Rust with an enum. The builder's `enumeration()` is moot: on SQLite it would be a plain TEXT column anyway.
5. **Composite primary keys** — `transcript_files (transcript_id, path)`, `voice_transcript (transcript_id)` → `table.primary([...])`.
6. **Generated/derived columns, `datetime('now')` defaults, the `updated_at` trigger** — `.default(db::raw!("datetime('now')"))` for defaults; `updated_at` refresh stays a raw `CREATE TRIGGER … AFTER UPDATE … BEGIN … END`, because `.use_current_on_update()` is MySQL/MariaDB only. Note the tension: `backend/schema.sql` itself has **zero** `CREATE TRIGGER` → memory-search.md; adding one in v2 is a behaviour change to decide, not to inherit.
7. **Unique partial index on `message_queue (channel, role, thread_id)`** — plain unique, fine in the builder.
8. **`indexed_at` bookkeeping columns survive** — they still drive the FTS/`vec0` expander, so they stay in the schema and `SearchExpanderService` ports across with them. This is the layer option A/C would have deleted.

