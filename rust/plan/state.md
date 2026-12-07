# Current State & Ground Rules
LOAD-WHEN: starting any task; you need the baseline commit, the governing rules, or the branch/commit rule
RELATED: INDEX.md, decisions.md, upstream-drift.md, ladder.md
SOURCE: §0 (16-33), §1 baseline + port-forward (34-52, 77-90), §15.8 (1407-1413), §16.4 (1445-1451)

## Census, hand-verified 6 Dec 23:30, **re-measured 7 Dec 11:15 after decision 39-A and after a clean rebuild** — replaces the deleted test as the source of truth
No machine check exists (decision 34), so this was measured against a real `migrate` on a fresh DB: **9 migration files, 9 migrations ran, zero `auth_sessions` hits anywhere in `src/` or `database/`**. The arithmetic closes exactly:
| set | count | how |
|---|---|---|
| **named** tables (`name not like 'sqlite_%'`) | **71** | `sqlite_master`, `type='table'` |
| table objects incl. `sqlite_sequence` | **72** | the 1 delta — `sqlite_sequence` is auto-created by the first `AUTOINCREMENT` table and is filtered out above |
| Chalie tables, each with a model | **33** | `grep -ho 'table = "…"' src/models/*.rs` → 33 distinct, and `pub mod` count in `models/mod.rs` = 33 |
| framework-owned, no model by design | **8** | `cache`, `cache_locks`, `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs`, `migrations`, `sessions` |
| virtual parents | **6** | 2 fts5 (`data_graph_fts`, `memory_graph_fts`) + 4 vec0 (`data_graph_key_vec`, `data_graph_value_vec`, `memory_map_cues_vec`, `scheduled_items_vec`) |
| shadow objects | **24** | fts5 → `_config`/`_data`/`_docsize`/`_idx` ×2 = 8; vec0 → `_chunks`/`_info`/`_rowids`/`_vector_chunks00` ×4 = 16 |
| **check** | 33 + 8 + 6 + 24 = **71** named, **72** objects | ✓ |
- **Zero phantom table names**: `comm -3` of the model table list against `sqlite_master` returns empty on the model side — every declared `table = "…"` exists. The pluralisation risk that made the census the point of pass 2 is clean across all 33.
- **Negative guard (decision 20)**: `episodes_fts`, `episodes_vec`, `lists_vec` → **0 objects**. `episodes` and `lists` survive as plain tables with no companion.
- **No model declares a timestamp its table lacks.** The 7 tables with neither `created_at` nor `updated_at` (`agents`, `emails_sent`, `message_queue`, `plan_tasks`, `projects`, `transcript_thinking`, `turn_executions`) were each checked individually — the `grep` hits are doc comments reasoning about the gap, e.g. `turn_executions.rs:15` "`started_at` IS NOT A MANAGED STAMP. The table has no `created_at`/`updated_at` at all".
- `schema.sql` column census re-confirmed at HEAD: **31** `created_at`, **9** `updated_at` occurrences. The framework auto-populates only when both exist, so 29 of 34 tables get no managed stamps at all — that is v1's shape, deliberately not "fixed".
- `emails_sent` is `(id, key, value)` — a key/value store, not an email log. Faithful copy, but name and shape disagree; worth a look at review.

## Pass 2 — machine check ran once, then was deleted per decision 34 (7 Dec 00:15)
`#236` built the census test after all (1,200 lines, `tests/pass_2_models.rs`) and ran it. **27 passed, 0 failed**, including `every_model_table_exists_in_the_migrated_database` and `every_model_column_list_matches_the_migrated_database` — so the hand-census above is now corroborated by a real run, for all **34** models, not just tranche 3. Its `src/testing.rs` harness (59 lines) survives; the test file does not: rule 34/DEV-WORKFLOW line 135+144 ("delete them before the commit") means it was moved out of the tree to `~/notes/chalie-port/scratch/pass_2_models.rs`, sha256 `086578e3…4ca437`, and `rust/tests/` is gone. Restore + file the bug marker if it ever earns its place.
- Tranche-3 headers carried **8 inflated v1 raw-SQL counts**; corrected at `cfd874b0` (doc comments only — non-comment changed lines measured **0**). I re-derived six with `grep -cE "\.execute(_raw|_script)?\("` at `cf9fa264`: `email_sent` 2, `list` 7, `memory_map` 5, `scheduled_item` 3, `user_synthesis` 1, `policy_blocked_log` 1 — all match its numbers, so it was right and the original headers were wrong.

## Ground rules — Dylan, 2 Dec 2026
- Rule 1, the Laravel way: where Chalie hand-rolled something because Python had no equivalent, use Laravel's built-in and delete the custom code. Laravel-native wins unless it breaks the product.
- Rule-1 reflex: if we wrote it, assume Laravel has it; check before porting it. Boilerplate is the part that stops needing tests.
- Broken is fine for now: first iterations are skeleton only; nothing runs from `rust/` until a later pass moves code out and wires it in.
- Track the baseline: everything anchored to one commit; port forward from it as `rc-1.4.0` and `main` move.
- Target version v2.0.0.
- Deletion is the point (Dylan, 2 Dec): "we drop a lot of custom code and essentially just do a bunch of boilerplate instead." Three named headline systems — mypy strict mode + gate apparatus, the custom ORM and hand-rolled SQL, hand-rolled threading/queue orchestration — all measured → python-surface.md §2.4.

## Locked by Dylan, 2 Dec 2026
| question | locked answer | consequence |
|---|---|---|
| DB engine (§4) | B — stay on SQLite | no native `full_text` / `db::search` / `vector()`; FTS5 + six `vec0` companions survive as raw SQL inside migrations; `SearchExpanderService` and `indexed_at` cursors port rather than disappear; portable single-file DB is a hard v2 requirement → database.md |
| Identity (§4) | promote `master_account` → `users` | Laravel auth, `Authenticated<User>`, policies, password reset, `remember_token` native; no custom guard for the account itself |
| Wire contract (§7.4) | go RESTful now | `resource!` replaces the CRUD groups; `-1` create sentinel dies; Rust route surface not diffable route-for-route against Python, so §2.2 becomes a mapping table; chat, Brain and wrapper clients change in the same pass → api.md |

## Pass 1A — the code has landed and the gate is green (measured in `rust/`, 5 Dec evening)
- Toolchain: `rust-toolchain.toml` pins `channel = "1.99"` with `components = ["rustfmt", "clippy"]`; `rustup toolchain install 1.99 --profile minimal` installed **rustc 1.99.1 / cargo 1.99.1** (`58cf8f9c3` 2026-10-13). No `--ignore-rust-version` anywhere in the build → spike-0a-build-facts.md §15.6.
- `vec0` is **statically linked, not loaded**: `sqlite-vec = "=0.1.9"` with `libsqlite3-sys = "=0.40.0"` (`bundled`), registered process-wide via `sqlite3_auto_extension` → spike-0a.md.
- Schema: **33 Chalie tables** (was 34 until decision 39-A deleted `auth_sessions` 7 Dec) — the **37** in `backend/schema.sql` at `cf9fa264`, minus the three bookkeeping tables decision 18 option D orphaned (dropped 6 Dec, decision 30), minus `master_account` (decision 31, `7e73074a`), minus `auth_sessions` (decision 39, applied 7 Dec), plus `users` (decision 19) — and **2 fts5 + 4 vec0** virtual tables, the census decision 20 left standing. Re-measured on a real file migrate 7 Dec: **9 migrations**, **72 objects in `sqlite_master` where type='table'**, closing as **33 Chalie + 8 framework (`cache`, `cache_locks`, `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs`, `migrations`, `sessions`) + 6 virtual parents + 24 shadow + `sqlite_sequence`**. An earlier line here said "36 real tables (= 34 + `migrations` + `sessions`)" — that predates the cache/jobs migrations and undercounted; quote the composition, not a bare total. Divergences from `schema.sql`: `transcript_files` is a surrogate `id` + `UNIQUE (transcript_id, path)` (decision 29, shipped) → memory-search.md, database.md, migrations-1a.md.
- Install model, decision 32 (6 Dec): **fresh install only.** No in-place 1.4 upgrade and no v1-baseline migration; the `IF NOT EXISTS` on every statement stays, but it is inert rather than an upgrade path. A first v2 run means re-onboarding (account + vault), which pairs with 31 → migrations-1a.md.
- Not shipped, deliberately: the `cache` and `jobs` tables (`laravel::cache::tables!()`, `laravel::queue::tables!()`). They land the day decision 8 is answered with any process set → migrations-1a.md, decisions.md #8.
- Seeders: the **249** policy triples are **compiled into** `database/seeders/policy.rs` as `const POLICY_SEED: &[Triple]` — **no asset file**. The `database/seeders/assets/policy_defaults.json` copy was deleted 6 Dec on Dylan's objection to two files where one does the job: 20,516 B JSON + 9,538 B seeder = 30,054 B over two files → 20,310 B in one, and `serde_json::from_str` plus its three error paths went with it. `settings` seeds from `seeders/settings.rs`. Re-measured on a real file migrate + seed: **249** rows, `external_agent` = **43 deny / 34 allow / 6 internal**, **83** distinct permissions, `policy_seed_version = 1.4.1-1`; a row deliberately drifted to `allow` came back `deny` on the next seed with the count still 249 → security-live-db.md.
- Gate: `cd rust && make check` = `cargo fmt --all -- --check` + `cargo clippy --all-targets -- -D warnings` + `cargo test --all-targets`, measured green in ~7 s. **The test leg runs 0 tests**: `rust/tests/` was deleted 6 Dec (`1dc2e7cd`) under decision 34, so fmt + clippy are the entire automated gate and no table census, virtual-table census or seeder assertion is enforced by code — every schema figure in this plan is hand-verified, not machine-checked. `src/testing.rs` and the `Makefile` stay as the harness for tests behind a reported bug → test-harness.md, DEV-WORKFLOW.md.
- Migrations: **8** files under `database/migrations/` — `0001_01_01_000000_create_sessions_table.rs`, then `2026_12_02_000100_create_identity_tables.rs`, `_000200_configuration_`, `_000300_conversation_`, `_000400_memory_`, `_000500_product_`, `_000550_create_auth_sessions_table_` (renamed 6 Dec, decision 30: it carried the bookkeeping trio, now holds only `auth_sessions`), `_000600_search_` → migrations-1a.md.

## Pass 2 — ORM models, tranche 1 landed at `2b5de4b1` (measured 6 Dec midday)
- **8 `#[model]` structs** in `rust/src/models/`: `users`, `threads`, `transcript`, `transcript_files`, `voice_transcript`, `policy`, `memory_graph`, `data_graph`, mounted by `src/models/mod.rs` + one `pub mod models;` in `lib.rs`. Python side being replaced: `backend/models/` **4,924 lines / 40 files** on top of a **530-line** hand-rolled ORM (`model.py` 221, `query.py` 266, `serializable.py` 43) which dies outright.
- `tests/pass_2_models.rs` **796 lines, 9 tests**: the `sqlite_master` census diff (every declared `table = "…"` against the real schema — a pluralisation guess is a runtime `no such table`, invisible at compile time), a per-model round trip, the key-shape probes, `db::Json` over plain TEXT, the `Setting` enum against the CHECK, the whole-second timestamp pin.
- Gate, re-measured by hand 6 Dec: fmt clean, `clippy --all-targets -- -D warnings` clean, **18 tests passed** (9 + 9), `make check` green.
- Framework gaps resolved, each with source: composite PK **unsupported** (`laravel-rust-model-macros-0.2.0/src/model.rs:1482` refuses a second `#[key]`) → surrogate id (decision 29); an integer key is `KeySource::Database` (`database-0.2.0/src/model/mod.rs:305`), so a `voice_transcript` create that omits `transcript_id` lets SQLite invent one — every create must pass it; `db::Json<T>` over plain TEXT round-trips but a column holding `''` fails to **decode**, surfacing as a query error not `None`; `#[derive(Enum)]` works and the `CHECK` is kept in the DDL as well so raw-SQL and seeder writes stay constrained → framework-hazards.md.
- **Tranche 2 in flight (6 Dec, ~14:06), and one duplicate agent killed on the way.** `src/models/agent.rs` (`agents`, PK `agent_id` — integer key, so `KeySource::Database`, create must pass it) and `src/models/auth_session.rs` (`auth_sessions`, `token TEXT PRIMARY KEY` → `KeySource::Input`, so the create requirement is enforced at **compile** time, `model-macros-0.2.0/src/model.rs:1065`) landed at 14:06. Neither is mounted in `mod.rs` (its mtime is still 03:48), so neither compiles yet, and **both cite `tests/pass_2b_models.rs`, which does not exist** — the same promise-before-write pattern that left tranche 1 half-done. #231 and #232 were both running this lane; #231 stopped, #232 continues and was told the two files are real, must not be rewritten, and must be mounted.
- **Census arithmetic from here:** 34 tables shipped. **16** models mounted in `src/models/mod.rs` (tranche 1's 8 + tranche 2's 8), so **18 tables still have no model**, and the framework `sessions` table may never need one. Measured at 16:00 — tranche 2's 8 have **zero test coverage**: `tests/pass_2_models.rs` keeps a hand-maintained `models()` list asserting `models.len() == 8`, so the gate was green while blind to them. Two orphan files (`agent.rs`, `auth_session.rs`) sat unmounted and therefore uncompiled; `auth_session.rs` duplicates the live `auth_sessions.rs` → test-harness.md, decisions-15-28.md #29.
- Decision 31's migration edit (`2026_12_02_000100_create_identity_tables.rs` minus `master_account`, plus its stale header comment, plus the census assertion) is **queued and deliberately not applied while #232 compiles against the schema** — dropping the table mid-run pulls it out from under its own gate.

## Baseline & provenance
| field | value |
|---|---|
| Upstream | `https://github.com/chalie-ai/chalie` |
| Default branch | `origin/main` |
| Branch ported from | `origin/rc-1.4.0` |
| Base commit | `cf9fa26443977a3e31ff50f90e2606ea7e7ddf74` |
| Base date | 2026-12-02 10:30:49 +0100 (Dylan Grech) |
| Base subject | Activity button restored in the top bar while subagents run; chat bundle rebuilt |
| Python version at base | `1.4.1` (`VERSION`, `backend/pyproject.toml`) |
| Working location | `/Users/dylangrech/dev/chalie-rust` |
| Working branch | `rc-2.0.0` — the branch Rust code lands on (was `rust-v2-port` while `rust/` was plan-only) → upstream-drift.md §16.3 |
| Code branch rule | commit and push to `rc-2.0.0` after each completed task → upstream-drift.md |
| Checkout kind | git worktree of `/Users/dylangrech/dev/chalie` (`gitdir: .git/worktrees/chalie-rust`) |
- Local `rc-1.4.0` was 42 commits behind `origin/rc-1.4.0` at branching; the base above is the remote tip. Do not re-anchor to the local branch head (`3b0554a0`, v1.4.0).
- Track `rc-1.4.0`, not `main`: `origin/main` is a release branch 262 commits behind, zero ahead; tip `5046b47f`, "release: v1.3.1-beta", 3 Sep 2026, `VERSION` = `1.3.1-beta`. Every port-forward pull comes from `rc-1.4.0`; merging `main` would be a regression.

## Port-forward procedure
- `git fetch origin`
- `git log --oneline cf9fa264..origin/rc-1.4.0` — what landed since our base
- `git rebase origin/rc-1.4.0` — or merge, once `rust/` has commits worth preserving
- `git rev-parse HEAD` — record the new base in the table above; update the Base commit row every rebase
- Python-side changes are re-read against the new base: the schema inventory → python-surface.md and the route table → api.md are the two things that drift.

## Housekeeping, measured
- 5 Dec: spike scratch `~/dev/chalie-lab/rust-spike-0a` deleted on Dylan's word — 1.5 GB, essentially all `target/debug/`, 15 `.sqlite` files plus `vec0.dylib`, two harnesses sharing one warm cache. `~/dev/chalie-lab` 1.8 GB → 241 MB; free space on the mini 53 GiB → 55 GiB. §15's numbers are now citations, not locally reproducible → spike-0a.md.
- `~/.chalie/app/data/code_agent_workspace` is 784 KB; left alone.
- §10's heading and §10.1's preamble both said "twenty-four"; the ledger has been at 27 since §14. Corrected → decisions.md.
- 4 Dec pre-code: `git status --porcelain` → `?? rust/`, HEAD `cf9fa264`, no Rust code. Superseded: `rust/` now carries an untracked skeleton (`Cargo.toml`, `rust-toolchain.toml`, `Makefile`, `src/`, `database/migrations/`, `database/seeders/`) under review by `code_agent #217`; `backend/` untouched.
- The `*:8462` MCP exposure (decision 21) is still unaddressed and was not part of the 5 Dec batch → security-mcp.md.
- Monolith `rust/PORTING_PLAN.md` is retained unmodified only until `code_agent #217` closes pass 1A, then deleted; history keeps it at commit `d7f8dd6a`.
- Monolith size at split time: **1,462 lines / 229,022 bytes** on disk — **1,454 / 228,489** when the split was specified.
- Split audit, done by grep and not by section count: every monolith line range **16-1462** is claimed by exactly one chunk, and **18 constants** were re-grepped. One fact was dropped by the first pass (§12.6 skills — including the live `source NOT LIKE 'skill:memory:store:%'` migration predicate) and restored by hand → corrections-figures.md, memory-search.md §12.6.
- 5 Dec evening re-split: §12.5/§12.16 (→ runtime.md), §12.10/§12.26 (→ providers.md), §2.4 (→ layers.md), §12.17 (→ test-harness.md) were duplicated in python-surface.md and are now single-sourced there; `channels-media.md` was created to close the dangling reference in decisions 11 and 14. Every chunk file now carries its own SOURCE line.
