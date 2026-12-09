# Database engine, skeleton and Pass 1A (the migration)
LOAD-WHEN: writing anything under `rust/database/migrations/`, the `rust/` skeleton, or a schema/type question
RELATED: decisions.md #1 #2 #18 #20 #23 #24, memory-search.md, spike-0a.md, upgrade.md, api.md, python-surface.md
SOURCE: §4 (254-281), §5 (282-313), §6 (314-394)

## Engine — LOCKED: option B, stay on SQLite (Dylan, 2 Dec; chosen over the recommended C)
- **B buys:** single-file, zero-daemon install survives as shipped; `VersionedDatabaseService` portability, the snapshot zip and the "a corrupt table costs only itself" safety net keep working → pass 9 (snapshot export/restore) is a near-straight port, not a re-design around `pg_dump`. Laravel supports SQLite fine — `?mode=rwc` creates the file.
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

## Pass 1A acceptance (§6.6)
1. `rust/app/database/migrations/` holds the files above; `build.rs` watches the directory.
2. `migrate` builds the full schema on SQLite — including the FTS5 and `vec0` virtual tables.
3. `migrate:status` reports a clean, in-order ledger.
4. A `#[laravel::test]` that boots the app, refreshes the database and round-trips one row in every table. **SQLite cost:** Laravel's per-test numbered database copies (`laravel_test_1`, `laravel_test_2`, …) are PostgreSQL/MySQL only; on SQLite the harness falls back to a single never-committed transaction, so **the suite runs serially** and sequence state is not reset → expect slower-than-Python runs until worked around → python-surface.md.
5. No reference anywhere in `rust/` to `schema.sql`, `VersionedDatabaseService` or `migrations/runner.py`.
6. Every raw-SQL search statement has at least one test, because `db::query!` does not type-check SQL text and the FTS5/`vec0` DDL is invisible to the schema builder.
### Amendment 9 Dec — the acceptance instrument (D11, applied under default B, overrulable)
Decision 34 forbids a Rust test unless a bug is filed at `dylangrech/chalie-issues`. Items 4 and 6 as written therefore cannot be signed off. Until Dylan rules otherwise the instrument is a manual run, in this order, at the tree being signed off:

1. `cargo fmt --all -- --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo check --all-targets` (covers `agent/`, `tools/`, `examples/`)
4. `cargo run -- migrate` from a deleted DB, then `cargo run -- migrate:status` — an in-order ledger, batch 1. This is the step that exercises the FTS5 and `vec0` DDL that items 2 and 6 were worried about; the schema builder cannot see those tables, the migrator can.
5. `cargo run -- route:list` — the single named instrument for route counts.
6. `cargo run --example agent_smoke` — the hand-run proof that the turn-loop seams execute (kept under D20's default).

Item 4 **struck**, superseded by 4–6 above. Item 6 **struck**, same reason; a `#[laravel::test]` version stays available behind a filed bug. The instrument is re-run at every phase sign-off — last full run at `a92f341d`: fmt/clippy/check exit 0, "9 migrations ran", ledger in order, table on disk exactly 7 columns, both token aggregates executed against fixture rows.

- `/health` and `/ready` must be named as acceptance items too — a contract with the shipping desktop app → desktop.md.


## Pointers — what this chunk no longer holds
§6.2 the initial migration set and §6.3 the schema-builder gaps that force raw SQL → migrations-1a.md. §6.4 type conversions and §6.5 the consequences to accept → types-consequences.md.
