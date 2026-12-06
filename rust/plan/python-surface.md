# Python surface — what is measured there, what dies, what stays ours
LOAD-WHEN: porting or sizing anything that is not the schema, the HTTP routes, the desktop shell or the search layer: services, models, agent runtime, provider layer, turn loop, tests.
RELATED: framework-fit.md (does Laravel own it?), runtime.md, providers.md, test-harness.md, layers.md, channels-media.md, media-ocr.md, memory-search.md, security-mcp.md, config-identity.md, ladder.md, corrections.md
SOURCE: §2 91-119 and §2.3 138-209's opening. What is LEFT here is the backend size, §2.1 database today and §2.3 dependencies, plus the pointer table below: §2.4's register is in layers.md, and §12.5/§12.10/§12.16/§12.17/§12.26 (689-718, 756-784, 939-964, 965-1004, 1198-1214) were duplicated in runtime.md, providers.md and test-harness.md, so this file's copies are gone — see the audit note at the foot of this file.

## Backend size at `cf9fa264`
- Whole backend: **766 Python files / 70,348 lines** excluding `tests/` (§2). First-party count in §12.17 is **545 files / 70,348 LOC** — same LOC, different file denominator.

## §2.1 Database today — the thing being dropped (schema truth; the Rust side of it is → database.md)
- Shape lives in `backend/schema.sql` (826 lines), applied by `services/versioned_database_service.py`.
- Every release opens a **new SQLite file** `data/chalie-<version>.sqlite`, builds it from `schema.sql`, then copies the previous release's tables forward one autocommit `INSERT-SELECT` at a time; an existing file is never altered in place — no `ALTER`, no `DROP`.
- A table SQLite cannot read costs only itself: logged, recorded in `database_lineage.failed_tables`, copy continues.
- One-time **data** migrations run separately via `migrations/runner.py` against a `schema_migrations` ledger inside the database, each self-checking with `needed(conn)` before `apply(db_path)`; **24** shipped data-migration modules (`migration_002_…` → `migration_026_threads_archived.py`).
- **37 real tables + 9 virtual tables.**
| Group | Tables |
|---|---|
| Conversation | `threads`, `transcript`, `transcript_files`, `transcript_thinking`, `voice_transcript`, `tool_calls`, `compactions`, `turn_executions`, `message_queue`, `agents`, `plan_tasks` |
| Memory | `episodes`, `data_graph`, `data_graph_edges`, `memory_graph`, `memory_map`, `user_synthesis` |
| Identity & auth | `master_account`, `auth_sessions`, `vault_config`, `vault_secrets`, `wrapper_tokens`, `projects` |
| Configuration | `settings`, `providers`, `tool_configs`, `mcp_client_servers`, `policy`, `policy_blocked_log` |
| Product features | `scheduled_items`, `lists`, `list_items`, `emails_sent` |
| Telemetry | `llm_call_log`, `policy_blocked_log` |
| Schema bookkeeping | `schema_version`, `database_lineage`, `schema_migrations` |
| FTS5 virtual | `episodes_fts`, `data_graph_fts`, `memory_graph_fts` |
| sqlite-vec virtual | `episodes_vec`, `scheduled_items_vec`, `lists_vec`, `data_graph_key_vec`, `data_graph_value_vec`, `memory_map_cues_vec` |
- Conventions the current schema encodes that a migration must undo or convert: JSONB→`TEXT`, `TEXT[]`→`TEXT` (JSON array), `TIMESTAMPTZ`→`TEXT` ISO-8601, UUIDs generated application-side into `TEXT`, vectors in **companion `vec0` tables joined by rowid**, booleans as `INTEGER`, soft deletes as `deleted_at`/`removed_at`/`tombstoned_at` `TEXT`.

## §2.3 Dependencies
- **62** direct PyPI dependencies, most because Python's standard library has nothing; the substitution map in framework-fit.md is the working list.

## Pointers — the sections of this chunk that now live in their own file
| section | now in |
|---|---|
| §2.4 the three layers to lose — mypy, the custom ORM, the hand-rolled queue | layers.md |
| §12.5 agent runtime | runtime.md |
| §12.10 provider layer | providers.md |
| §12.16 turn loop | runtime.md |
| §12.17 test harness | test-harness.md |
| §12.26 second backend drift — the provider retry policy | providers.md |

De-dup audit (5 Dec): §12.5, §12.10, §12.16 and §12.26 existed in BOTH this file and runtime.md / providers.md. Their copies here were removed; the other copies were re-grepped value-for-value against this file (52 + 75 + 96 + 28 value tokens) and only two things were genuinely absent there — the "channel means two unrelated things" paragraph, and the Local-AI / voice-path bullets — both moved verbatim to channels-media.md and media-ocr.md. Nothing else was deleted.
