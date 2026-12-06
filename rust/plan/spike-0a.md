# Spike 0a — `vec0` through Laravel for Rust: CLOSED, measured 4 Dec
LOAD-WHEN: writing vector/FTS code or migration signatures, the pre-DDL safe-keep, or the crate/toolchain pins
RELATED: decisions.md #1 #6 #12 #18 #20 #24, database.md, upgrade.md, memory-search.md, desktop.md, corrections.md
SOURCE: §15.1–§15.7 (1276-1406) — only §15.1–§15.3 (the harness, Q1, Q2, Q3) is here; §15.4/§15.5 (Q4, Q5) → spike-0a-alter-safekeep.md, §15.6/§15.7 → spike-0a-build-facts.md. §15.8 housekeeping is in state.md
CHILDREN: spike-0a-alter-safekeep.md, spike-0a-build-facts.md

## Harness and versions — measured, not assumed
- Harness `~/dev/chalie-lab/rust-spike-0a` — scratch, outside both repos; nothing written into `chalie` or `chalie-rust`. Now **deleted** (1.5 GB, 5 Dec) → these numbers are citations, not locally reproducible → state.md.
- `code_agent #214` completed Q1–Q3 and crashed before Q4/Q5; the crash notice was noise — logs and the `.sqlite` files were already on disk. Everything below is read off `out/q1_*.log`, `out/q2_*.log`, `out/q3_static.log` plus own re-probes of the surviving files with `sqlite3 "file:…?mode=ro"`.
- Pins: `laravel-rust =0.2.0` (`default-features = false`, feature `database-sqlite`), `sqlx =0.9.1` (features `sqlite`, `runtime-tokio`, `sqlite-bundled`, `sqlite-load-extension`), `libsqlite3-sys =0.40.0`, `sqlite-vec =0.1.9`. `SELECT sqlite_version()` → **3.54.1**; `pragma_compile_options` → `ENABLE_FTS5`, `ENABLE_LOAD_EXTENSION`.
- Because the amalgamation is compiled in, **the SQLite version v2 ships is fixed at build time** — no dependence on the macOS system library. Worth having independently of everything else here.

## Q1 — how `vec0` reaches the framework's pooled connections
| path | measured result |
|---|---|
| **Static** — `sqlite-vec`'s C compiled into the binary, registered process-wide with `sqlite3_auto_extension(sqlite3_vec_init)` | `pragma_module_list` → `fts5` **and** `vec0`; `vec_version()` → `v0.1.9`; `CREATE VIRTUAL TABLE docs_vec USING vec0(body_embedding float[4])` → OK, 5 objects in `sqlite_master`. **No shared library, no `load_extension`, no `dlopen`** |
| **Dynamic** — `SqliteConnectOptions::extension_with_entrypoint("vec0.dylib", "sqlite3_vec_init")` | Same output as static — **but the test does not isolate the dylib** (the static crate is linked into the same binary). Treat the dylib path as **unproven** |
| **SQL load** — `SELECT load_extension(…)` via `ConnectionConfig::initialize(sql)` | Every probe → `pool timed out while waiting for an open connection`; the database file is **0 bytes**. The path does not boot |
| SQL `load_extension('definitely-not-a-module')` | `not authorized` in **every** mode, including the static one: sqlx compiles SQLite with `ENABLE_LOAD_EXTENSION` but never authorises the SQL function |
| **None** | `fts5` only; `vec_version()` → `no such function`; `CREATE VIRTUAL TABLE … vec0` → **`no such module: vec0`** — the exact Python-side failure, reproduced on the Rust side |
- **Decisions 6 and 12 lose their hardest half.** The signing argument in desktop.md hangs on a sidecar that `dlopen`s a SQLite extension `.dylib` failing macOS **library validation** under `hardenedRuntime`, unless that `.dylib` carries the same Team ID or `com.apple.security.cs.disable-library-validation` is supplied. The static path has nothing to `dlopen`: **that entitlement and the same-Team-ID constraint on a `vec0.dylib` fall away.** Decision 12 keeps its Developer ID, notarisation and updater obligations; decision 6's remaining half — does this hold **inside a signed `.app` bundle** — is still untested, because none of this ran inside one.
- Crate fact (first agent-reported, then verified by the author, and the reason is worse than reported — see §15.6): the `=0.1.9` pin is correct.

## Q2 — virtual tables inside migrations, and what actually rolls back
- Three migrations (content table, FTS5 external-content, `vec0`) applied cleanly and were recorded in `migrations` with `batch = 1`; `PRAGMA integrity_check` → `ok`. Held for **both** signature shapes: `&mut AnyTransaction<'_>` (framework wraps it in a transaction) and `&AnyConnection` (it does not).
- **The blanket claim in §4/§6.3 that "SQLite will not create a virtual table inside a transaction" is withdrawn.** Not true of laravel-rust 0.2.0 over sqlx 0.9.1 with the bundled amalgamation. `2026_12_02_000600_create_search_tables` does **not** have to be non-transactional; the lever is chosen **per migration by its function signature**, not by config → database.md.
- Rollback, re-probed on the two files the agent left behind — a fourth migration that writes a row then fails on a missing table:
| set | `SELECT count(*) FROM docs` | meaning |
|---|---|---|
| `fail_tx` | **0** | the failing migration's own write rolled back |
| `fail_nontx` | **1** (written before the failure) | the non-transactional shape rolls back nothing |
- In both, migrations 1–3 stayed applied **and recorded**; the failing one was not recorded; `integrity_check` → `ok`. With no extension at all, migration 3 fails `no such module: vec0`, migrations 1–2 are recorded, integrity `ok` — **a `vec0`-less boot is possible but leaves a permanently half-built schema.**
- **This changes the rationale for the safe-keep, not the verdict:** the measured reason is that a failed run leaves the one live file at a partially-built schema and nothing undoes the migrations that already succeeded, and any deliberately non-transactional migration does not roll back even its own DML. The pre-DDL copy is still mandatory under option D → upgrade.md.

## Q3 — real KNN and real FTS through the framework's own APIs
- Setup: 5 migrations (content table, FTS5, `vec0` L2, `vec0` cosine, three FTS sync triggers), 5 docs, `float[4]`.
- Writes into the `vec0` companion work through **both** `db::query!` with a bound little-endian blob and `db::table().insert(values!)`. Round trip exact: `[1,0,0,0]` in → `[1.0, 0.0, 0.0, 0.0]` out.
- KNN by blob: `WHERE body_embedding MATCH {blob} AND k = 3 ORDER BY distance` → `1 / 0.0`, `3 / 1.0`, `5 / 1.4142135`. Identical through the query builder, and identical joined to `docs` so a hit resolves to its content row. KNN by text form `vec_f32('[1,0,0,0]')` also works — handy for hand-written debug queries.
- Cosine distances: `0.0 / 0.2928932 / 1.0 / 1.0 / 2.0`. L2: `0.0 / 1.0 / 1.4142135 / 1.4142135 / 2.0`. Both match the harness's independently computed values — **the distances are correct, not merely non-erroring**.
- Guardrails are hard errors, so they become testable invariants: no `k =` and no `LIMIT` → `A LIMIT or 'k = ?' constraint is required on vec0 knn queries.`; a 3-dimension query against `float[4]` → `Dimension mismatch for query vector for the "body_embedding" column. Expected 4 dimensions but received 3.`
- FTS5 external-content plus the three sync triggers: `MATCH`, `highlight()` and a join back to `docs` all work; an `UPDATE` surfaced the new term `rye`, dropped the old `sourdough`, and a `DELETE` removed the row from the index.
- **Finding that decides the shape of the Rust search layer — the framework's own search surface is not available on SQLite:** `db::table("docs").similar_to()` → `vectors run only on PostgreSQL with pgvector and on MariaDB 11.7 or later`; `col("body_embedding").cosine_distance()` → the same; `db::search()` → `full-text search runs only on PostgreSQL and MySQL, not SQLite`.
- So `laravel-rust-search` is **out**. Every vector and full-text query in v2 is hand-written SQL through the framework's connection: the Laravel-native way for search on SQLite is a thin Chalie-owned repository layer over `vec0` and FTS5, not a framework feature.

## Pointers — what this chunk no longer holds
Q4 the alter-table trap and Q5 the pre-DDL safe-keep → spike-0a-alter-safekeep.md. §15.6 the two build-gating facts, and §15.7 the cross-check, three extra facts and the lane collision → spike-0a-build-facts.md.
