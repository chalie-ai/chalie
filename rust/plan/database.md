# Database engine, skeleton and Pass 1A (the migration)
LOAD-WHEN: writing anything under `rust/database/migrations/`, the `rust/` skeleton, or a schema/type question
RELATED: decisions.md #1 #2 #18 #20 #23 #24, memory-search.md, spike-0a.md, upgrade.md, api.md, python-surface.md
SOURCE: §4 (254-281), §5 (282-313), §6 (314-394)

## Engine — LOCKED: option B, stay on SQLite (Dylan, 2 Dec; chosen over the recommended C)
- **B buys:** single-file, zero-daemon install survives as shipped; `VersionedDatabaseService` portability, the snapshot zip and the "a corrupt table costs only itself" safety net keep working → pass 9 (snapshot export/restore) is a near-straight port, not a re-design around `pg_dump`.
- **B costs:** rule 1 cannot apply here — no Laravel-native full-text or vector path on SQLite, so we keep writing our own. Every FTS5 and `vec0` statement is raw SQL in a migration, `db::query!` never type-checks that SQL, and `SearchExpanderService` plus the `indexed_at` bookkeeping columns survive into v2 rather than being retired.
- **B simplifies:** no `match tx.driver()` branching — SQLite is the only branch; §6.3 gets shorter, not longer.
- **Revisit trigger:** if the raw-SQL FTS5/`vec0` surface proves unmaintainable in Rust, A and C stay on the table. Cheap to reverse before pass 9, expensive after.
- Docs fact: the schema builder supports PostgreSQL, MySQL, MariaDB and SQLite — but `full_text()` / `db::search()` are **PostgreSQL, MySQL, MariaDB only**, and `vector()` / `ensure_vector_extension()` are **PostgreSQL (pgvector) and MariaDB 11.7+ only**. Neither is available on SQLite.
- Options as considered (reasoning trail, not re-litigated in pass 8): **A PostgreSQL + pgvector** — `db::search`/`vector()` native, FTS5 tables, the six `vec0` companions, `SearchExpanderService` and its `indexed_at` cursors all disappear, ranking/`.websearch()`/`.language()`/HNSW cosine free; costs the single-file zero-daemon install, snapshot Time-Machine, portability, the corrupt-table safety net, plus `pgvector` and `pg_dump`/`psql` on the host. **C SQLite dev/tests + Postgres production** — native search+vector in production, cheap local dev, engine-specific DDL from one definition; costs two engines to keep honest, FTS/vector migrations branching on `tx.driver()`, and those features untestable locally without a Postgres test db. **Recommendation was C** on rule-1 grounds; overruled because the single-file local-first database is not negotiable.
- **Identity — LOCKED: promote `master_account` → `users`.** Laravel auth, `Authenticated<User>`, policies, password reset, `remember_token` all expect a `users` model; `master_account` is a one-row table with `password_hash`, so the promotion is a rename plus two added columns and the whole auth surface becomes native instead of a custom guard for as long as Chalie exists. `2026_12_02_000100_create_identity_tables.rs` creates `users` directly — no rename step, nothing has shipped. Cost caveat → config-identity.md (the credential *is* the vault key).

## Skeleton under `rust/` (layout the plan assumes; crate name fixed by the framework: the library is always `app`)
```
rust/
  Cargo.toml                   features: database-sqlite, redis, reverb
                               NOT database-postgres (option B); NOT inertia until decision 10 locks
  build.rs                     cargo::rerun-if-changed = database/migrations, database/schema
  database/migrations/         every .rs file, flat, no subdirectories
  database/schema/             schema:dump output, committed
  src/app.rs                   configure(): middleware, migrations!, schema!, ticks
  src/lib.rs                   every mod line — a missing mod silently skips the file and its attributes
  src/routes/                  api.rs (the 55 controllers), auth.rs, channels.rs, console
  src/http/handlers/           one module per controller group
  src/http/middleware/         VaultSealed, CookieOnly, BearerWrapper
  src/models/ src/validate/ src/dto/ src/jobs/ src/console/ src/config/
                               config/: database.rs, cors.rs, services.rs, queue.rs, reverb.rs
  tests/                       #[laravel::test] — HTTP tests over views/routes are mandatory
```
- Consume the framework's table macros rather than hand-writing: `laravel::session::table!()`, `laravel::cache::tables!()`, `laravel::queue::tables!()`, `laravel::feature::table!()`, and `laravel::workflow::tables!()` if durable multi-step jobs get used.

## Pass 1A goal — delete the schema builder entirely
- Gone: `backend/schema.sql`, `services/versioned_database_service.py`, `migrations/runner.py`, `migrations/migration_*.py`, the `schema_migrations`/`schema_version`/`database_lineage` tables → replaced by an initial set of Laravel migration files creating today's schema.
- §6.1 clean swap: Chalie's runner already records one row per applied step and skips applied ones, as Laravel's `migrations` table does keyed by filename; Chalie's `needed(conn)` becomes the `migrate:fresh` model. Gains: migrations compiled into the binary (no SQL file shipped), one transaction per migration with clean rollback, typed query APIs *inside* the migration.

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

## Type conversions (§6.4)
| Chalie today | Laravel column | Rust field |
|---|---|---|
| `INTEGER PRIMARY KEY AUTOINCREMENT` | `table.id()` | `i64` |
| `TEXT` uuid primary keys (`episodes`, `lists`, `tool_configs`, `mcp_client_servers`, `wrapper_tokens`) | `table.uuid()` / `foreign_uuid()` | `laravel::str::Uuid` |
| `TEXT` ISO-8601 timestamps | `table.timestamp()` (UTC) / `timestamps()` | `laravel::time::Timestamp`, `Option<T>` when nullable |
| `TEXT` holding JSON | `table.json()` | `serde_json::Value` or `db::Json<T>` |
| `INTEGER` 0/1 booleans | `table.boolean()` | `bool` |
| `BLOB` (vault nonces, wrapped keys, `providers.api_key`) | `table.binary()` | `Vec<u8>` |
| `REAL` lat/lon/weights | `table.double()` | `f64` |
| `deleted_at` / `removed_at` / `tombstoned_at` | `table.soft_deletes()` where it is a real soft delete | `Option<Timestamp>` |
| companion `vec0` table joined by rowid | stays a `vec0` virtual table, raw SQL in `000600`; source keeps `INTEGER PRIMARY KEY` so the rowid join holds | `Vec<f32>` on the model; the companion holds the blob |
| FTS5 `content=` shadow table | stays an FTS5 virtual table, raw SQL in `000600` | raw `MATCH` SQL — there is no `db::search` on SQLite |
- Vault stays envelope encryption with a passphrase-derived KEK: Laravel's `Encrypted<T>` is app-key-based and has no notion of a sealed state → do **not** blindly convert `vault_secrets`. `providers.api_key` and `settings.encrypted_value` are good candidates once the vault is a container-bound service.

## Consequences to accept, not paper over (§6.5)
- **Forward-only.** No `down()`, no rollback command; undo is a new forward migration.
- **Never edit or rename a released migration** — tracked by filename: an edited one never re-runs, a renamed one runs twice. During pre-release development edit freely and `migrate:fresh`.
- **The schema becomes a build artifact** — `migrations!` embeds the `.rs` files at compile time; `build.rs` must watch the directory or new files are silently invisible.
- **`migrate` takes no distributed lock** — fine for a single machine, but a deployment step must run it once.
- **`migrate:fresh` drops everything**, including objects created outside Laravel — including the `vec0` and FTS5 tables on a SQLite file not yet migrated. Never point it at a real data directory.
- **The per-row user-local cron in `scheduled_items` is domain state** — Laravel's scheduler is statically defined in `#[schedule::tasks]` and every time is UTC. Keep the DB-driven poller as *one* scheduled task reading `scheduled_items` and firing; do not express 26 user-defined recurring schedules as Laravel schedule entries.
- **`db::query!` does not validate SQL against the live schema at compile time**, despite the marketing — only model column descriptors and the `create!`/`update!`/`row!`/`joined!` macros are compile-checked. Every raw-SQL migration and hand-written search query needs a real test.
- **The per-release database file was a live decision, not a settled deletion** (corrected 3 Dec after reading `versioned_database_service.py` in full): the first draft asserted the model "goes away" and understated the deletion by an order of magnitude — **728 lines** with per-table autocommit isolation, an explicitly reverted in-place converge from 1.3.0, `vec0`-copies / FTS5-rebuilds / shadow-table exclusion, `sqlite_sequence` carry, and a **3-file retention window = two releases of working downgrade**. Chalie performs **no DDL at upgrade at all**, which makes the two models far more compatible than assumed. Answered by decision 18 (option D) → upgrade.md. Either way staying on SQLite saves the export path: a snapshot is still a `pyzipper`-equivalent zip of one `.sqlite` file, so pass 9 stays a port.

## Pass 1A acceptance (§6.6)
1. `rust/app/database/migrations/` holds the files above; `build.rs` watches the directory.
2. `migrate` builds the full schema on SQLite — including the FTS5 and `vec0` virtual tables.
3. `migrate:status` reports a clean, in-order ledger.
4. A `#[laravel::test]` that boots the app, refreshes the database and round-trips one row in every table. **SQLite cost:** Laravel's per-test numbered database copies (`laravel_test_1`, `laravel_test_2`, …) are PostgreSQL/MySQL only; on SQLite the harness falls back to a single never-committed transaction, so **the suite runs serially** and sequence state is not reset → expect slower-than-Python runs until worked around → python-surface.md.
5. No reference anywhere in `rust/` to `schema.sql`, `VersionedDatabaseService` or `migrations/runner.py`.
6. Every raw-SQL search statement has at least one test, because `db::query!` does not type-check SQL text and the FTS5/`vec0` DDL is invisible to the schema builder.
- `/health` and `/ready` must be named as acceptance items too — a contract with the shipping desktop app → desktop.md.
