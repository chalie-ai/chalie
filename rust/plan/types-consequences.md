SOURCE: database.md §6.4 (type conversions) and §6.5 (consequences to accept, not paper over) — moved verbatim out of database.md on 5 Dec, which now carries a pointer here.
LOAD-WITH: database.md, migrations-1a.md, python-surface.md §2.1, config-identity.md, memory-search.md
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

