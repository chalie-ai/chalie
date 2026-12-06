# INDEX — the porting plan, split into chunks
LOAD-WHEN: always, first, by itself. RULE: open a chunk only when its LOAD-WHEN/RELATED line matches the task. The monolith `rust/PORTING_PLAN.md` (1,462 lines / 229,022 B) is **DELETED** as of 6 Dec — pass 1A closed and committed at `8532bd89`; recovery: `git show d7f8dd6a:rust/PORTING_PLAN.md` (sha256 `e6e14f3e…1ad628`, verified before deletion). One fact, one chunk; elsewhere a pointer. §-numbers are the stable key; a SOURCE line's line numbers cite the monolith as at 5 Dec. Framework docs, skills bundle and the nine audits → framework-docs.md §11.

## CURRENT STATE — one screen (6 Dec midday)
| field | value |
|---|---|
| Branch | `rc-2.0.0`, base `cf9fa264`; commit **and push** per task → state.md |
| Pass 1A | code **landed** `8532bd89`, gate **green** — but since `1dc2e7cd` the gate is **fmt + `clippy -D warnings` + 0 tests**: `rust/tests/` was deleted under decision 34, so no census, virtual-table count or seeder assertion is machine-checked any more. Everything below is hand-verified → state.md, test-harness.md, DEV-WORKFLOW.md |
| Toolchain | rustc/cargo **1.99.1**, `channel = "1.99"` in `rust-toolchain.toml`; no `--ignore-rust-version` → spike-0a-build-facts.md |
| vec0 | static-linked at `sqlite-vec =0.1.9` + `sqlite3_auto_extension`; no `.dylib`, no `load_extension` → spike-0a.md |
| Schema | **34 tables shipped.** `backend/schema.sql`'s 37, **minus** the three bookkeeping tables decision 30 dropped, **minus** `master_account` (decision 31, applied 6 Dec `7e73074a`), **plus** `users`; **2 fts5 + 4 vec0**; **249** policy triples **compiled into `seeders/policy.rs`** — the JSON asset was deleted 6 Dec, two files for one seed bought nothing (`56b7be03`). Divergences from `schema.sql`: `transcript_files` = surrogate `id` + `UNIQUE (transcript_id, path)` (decision 29, shipped) → migrations-1a.md, memory-search.md |
| Install model | **fresh install only**, decision 32: no in-place 1.4 upgrade, no v1-baseline step, a first v2 run re-onboards the account and vault. The `IF NOT EXISTS` in every migration is therefore inert, not a migration path → decisions-15-28.md #32, migrations-1a.md |
| Upgrade model | decision 18 option **D**, amended 6 Dec: in-place **forward-only** migrations, one live file, **no pre-DDL safe-keep, no restore tooling**; 0.2.0 has no `down()` (`docs/migrations.md:95`) → decisions-15-28.md #18 #26, upgrade.md |
| Upstream | **23 commits** past base, `VERSION` now **1.4.3**; re-measured 6 Dec: **−37,810** lines, much of it decision 34's two house-style policies, not feature work; `54800b0a` deleted the compaction code this plan describes. **This machine has self-upgraded twice** — the live file is `chalie-1.4.3.sqlite` (21:39), so any fix applied to `chalie-1.4.1.sqlite` is against a dead file → upstream-drift.md, decisions-15-28.md #33 |
| Live risk | decision 21 **deferred by design** 6 Dec: MCP on `*:8462`, no auth, unchanged. v2 direction = an enable/disable switch, operator protects it; no token → security-mcp.md |
| Decisions | **36 rows; 6 still open** (7, 8, 11, 24, 33 + spike 0b behind 9). 5 Dec: 4, 17, 19, 20, 26 answered; 12 + 13 deferred past v2. 6 Dec: 21 deferred by design, 26 amended (**no safe-keep**), 27 moot, **29 + 30 + 31 + 32 answered**, **8 deferred to pass 5**. **6 Dec evening: 9 (framework broadcasting), 10 (**LOCKED — keep the Vue SPA**, one pnpm workspace is already one codebase and mobile reuses the REST API), 14 (pure Rust `ort`), 16 (Rust crates where they exist, **byte-exact wire parity** as the gate), 22 (**rule = framework first, crate second, own code third**), 23 (**ship the strict seed**) ANSWERED; 17 answered — **the restart rule stays**; 11 left open by him; 24 deferred again. **34 ANSWERED** — both v1 house rules adopted, gate tests deleted in `1dc2e7cd`; the one fork it leaves is still unanswered: does the no-comments rule also strip the `path:line` provenance comments in 8 files. **35 ANSWERED** — RESTful now: `{success, result, pagination}` dies in v2, plain bodies + real status codes, and the ~16,000-line client spec rewrite is budgeted as its own pass. **36 ANSWERED** — every commit now carries `co-authored by @chalie-ai`, appended by `rust/githooks/prepare-commit-msg` so no agent has to remember it; this reverses the lane's own "no Co-Authored-By" sentence in DEV-WORKFLOW §Commits. **Open rows now: 7, 8, 11, 24, 33, and spike 0b behind 9** — 33 being **which ref v2 mirrors (base 1.4.1 vs upstream 1.4.3, 23 commits)** → decisions.md + decisions-15-28.md (both, always) |
| Lane now | **pass 1B — the HTTP surface.** Measured at `cf9fa264`: `ROUTES` table = **51 mounted controllers** (12 `Endpoint` + 39 `Action`) across **19 slugs**, plus `user_auth.py` (4 routes), `system.py` (9), health (`/health`, `/ready`, `/metrics`), 4 static SPA routes. **The plan's "55 controllers" was wrong** → corrections.md. Rust side had **zero routes** at 21:40 (`app.rs` was `with_migrations()` only) — `#234` died producing no HTTP code, so `#235` restarted the tranche at 22:16 with a deliberately narrow brief: mount the whole table with typed DTOs and 501 bodies, RESTful shape per decision 35. No routes are reviewable until it lands → api.md, api-translations.md |
| Frontend | pnpm workspace, one lockfile: `apps/interface` 145 files / **30,627** lines, `apps/brain` 55 / **5,383**, `packages/shared` 22 / **761**. Decision 10 keeps it; Inertia rejected because it yields **no JSON API** for a mobile client → frontend.md |
| Pass 2 models | tranche 1 `2b5de4b1` + tranche 2 **`168dae35`**: **17 model structs over 16 of the 34 tables**, each with an explicit `table = "…"`. Gate green by hand-run `make check`: fmt clean, `clippy --all-targets -D warnings` clean — but the tests named there (9 pass 1A + 9 pass 2, including the census diff of every declared table and column against real `sqlite_master`) **no longer exist**, deleted in `1dc2e7cd`. That census is hand-verified only now, and 8 model doc comments still cite the deleted files. **18 of the 34 tables still have no model** → state.md |
| Plan | **42 files** = 41 chunks + INDEX. Monolith deleted. Mandatory load = INDEX alone, not 229,022 B; every CORE load set ≤ 25 KB with INDEX → corrections-figures.md |

## Chunks — file | bytes | what is in it | when to load it
| file | B | what is in it | when to load it |
|---|---|---|---|
| state.md | 7543 | ground rules, baseline, port-forward, pass-1A gate facts | any task |
| decisions.md | 8739 | ledger rows **1-14 ONLY** + answer order — never load this without the row below | a decision |
| decisions-15-28.md | 21162 | rows **15-39** — filename is stale, it carries 15-39: providers 16, restart 17, upgrade model 18, single-user 19, deleted virtual tables 20, MCP 21-22, seed 23, safe-keep 25-27, fresh-install 32, **33 which ref to mirror, 34 house style, 35 the envelope, 36 the commit signature, **37 auth guard, 38 queues + scheduler, 39 sessions-vs-auth_sessions**. **21,162 B after row 36 — over the 8 KB chunk budget: pull the row you need, not the whole file** | rows 15-39 |
| auth-processes.md | 13113 | **AUTH + PROCESS MODEL**, rows 8 / 37 / 38 / 39: what 0.2.0 gives free vs the 3 Chalie-owned auth pieces, the vault predicate, the 433-line auth surface being deleted, cron/timer surface (591 lines) being replaced, `schedule:run` / `schedule:work` / `queue:work` / `reverb:start` + their 3 caveats, the 4-process set and its collapse levers, the `sessions` vs `auth_sessions` contradiction | pass 3, pass 5, pass 6, sidecar |
| ladder.md | 7317 | passes 0-9, pass-0 spikes, what pass 1A commits hold | a pass |
| database.md | 6655 | engine B LOCKED, `rust/` skeleton, pass-1A acceptance | engine/schema |
| migrations-1a.md | 5480 | §6.2 migration set, §6.3 builder gaps forcing raw SQL | a migration |
| types-consequences.md | 4052 | §6.4 type conversions, §6.5 consequences to accept | a column type |
| spike-0a.md | 8076 | CLOSED: versions, Q1 `vec0` loading, Q2 virtual tables, Q3 KNN+FTS | vectors/FTS |
| spike-0a-alter-safekeep.md | 7277 | Q4 the `->change()` rebuild trap, Q5 safe-keep vs plain `cp` | DDL/safe-keep |
| spike-0a-build-facts.md | 6584 | §15.6 toolchain and pin facts, §15.7 cross-check | build/pins |
| upgrade.md | 7345 | decision 18 option D, the safe-keep, decisions 26, 27 | install/`.sqlite` |
| upgrade-old-model.md | 4325 | §12.15 the deleted versioned-file model, its traps | why option D |
| api.md | 6325 | HTTP surface today, §7 pass 1B: translations, auth, wire | routes/DTOs |
| api-translations.md | 3550 | §7.2 direct and §7.3 auth translations, the route-by-route mapping | pass 1B route work |
| frontend.md | 7289 | three Vue 3 workspaces, Flask as asset server, decision 10 | client paths |
| frontend-pass-1b.md | 5210 | unreproduced figures; pass 1B's seven items, not Inertia | pass 1B plan |
| desktop.md | 7317 | the Tauri 2 app, one process vs a process set, §12.9 | `desktop/` |
| desktop-realtime.md | 7197 | §12.18 sidecar mechanics, §12.4 realtime's corrections | WS/`/health` |
| config-identity.md | 5405 | five config layers, `CHALIE_HOME`, traps, absorb vs keep | `src/config/` |
| identity.md | 6209 | identity at baseline, three surfaces to fix not inherit | auth/sessions |
| python-surface.md | 4490 | backend size at `cf9fa264`, §2.1 database, §2.3 deps | sizing a pass |
| layers.md | 5676 | §2.4 the three layers to lose: mypy, ORM, threads | deleting them |
| runtime.md | 3441 | §12.5 runtime ~52,000 lines, §12.16 loop 11,035 | the act loop |
| turn-loop.md | 6244 | §12.16 turn loop 11,035 lines; the hand-over rows are superseded by upstream | the act loop |
| providers.md | 6614 | §12.10 providers 7,472 lines, §12.26 retry drift | provider wire |
| channels-media.md | 6580 | five transports 5,419 lines, `configs/` 25/1,671, decisions 11+14 | transports |
| media-ocr.md | 5284 | media, OCR, the 2,708-line model stack, decision 14 | OCR/ASR/TTS |
| memory-search.md | 7509 | §12.19 virtual-table map, §12.6 skills + live predicate | FTS5/vec0 SQL |
| memory-sync.md | 4629 | §12.23 sync engine: the freshness hole nothing heals | pass 8 |
| test-harness.md | 5728 | §12.17 42,013 test lines, zero machine-enforced gates | a gate claim |
| security-mcp.md | 7455 | two unrelated MCP subsystems, the `*:8462` exposure | MCP/security |
| security-live-db.md | 7020 | the live `policy` table vs the seed, `insert_or_ignore` | the 249 rows |
| framework-fit.md | 7889 | rule one and its reach, §3 the substitution map | a substitute? |
| framework-hazards.md | 3026 | §9 known hazards carried forward | framework code |
| framework-docs.md | 6650 | §11 crate docs, skills, web mirror, the nine audits | before an API |
| gap-register.md | 7631 | §12 gap register, §12.12 ADOPT/PARTIAL/NONE ledger | sizing a pass |
| upstream-drift.md | 12396 | base, drift log (**23 commits / 338 files / +9,365 −37,810 / VERSION 1.4.3** as of 6 Dec), commit anatomy, re-measures. OVER the 8 KB chunk budget after the 6 Dec append — pull the drift-log table row, not the whole file | rebasing |
| corrections.md | 11614 | claims withdrawn with `~~` in the source, plus a plain-text register of my own errors incl. the stale-tree measurement trap | a struck claim |
| corrections-figures.md | 6155 | figures re-measured by the audit; stale strings | a figure |
| corrections-reversed.md | 7778 | claims reversed by later measurement | an old verdict |

Chunks over the 8 KB budget are left whole rather than fragmented, on purpose: auth-processes.md (13,113 B — its chain Reverb → needs queue → needs `jobs` table → process set → sidecar breaks if split), decisions-15-28.md (row-dense), upstream-drift.md, spike-0a.md, and INDEX.md itself, which is over its 7 KB budget because it carries the whole chunk table. The byte column is measured from disk on 6 Dec.

## LOAD SETS — binding rule: CORE + this INDEX ≤ 25 KB. The REST is optional; pull it only when its trigger fires
**Pairing rule, added 6 Dec after I found the defect: `decisions.md` holds rows 1-14 and `decisions-15-28.md` holds rows 15-39. Until 6 Dec every load set named only the first, so an agent told to load "the decisions" never saw rules 18, 20, 22, 23, 25, 26 or 32 — the ones that actually constrain what it writes. Load both or neither.**
- **pass 1A / migrations — CORE 22,687 B with INDEX:** state.md migrations-1a.md. REST: database.md decisions.md types-consequences.md spike-0a.md spike-0a-build-facts.md memory-search.md. Before DDL add spike-0a-alter-safekeep.md upgrade.md; before trusting an FTS5/`vec0` claim add corrections-figures.md corrections-reversed.md.
- **pass 2 models — CORE 24,716 B with INDEX:** state.md memory-search.md. REST: layers.md database.md decisions.md (#19 #20) config-identity.md types-consequences.md.
- **pass 1B API — CORE 21,199 B with INDEX:** api.md frontend-pass-1b.md. REST: **decisions.md + decisions-15-28.md** database.md types-consequences.md framework-fit.md corrections.md frontend.md. Auth layer is small enough to read whole: `api/auth.py` **61 lines**, `user_auth.py` 215, `api/__init__.py` 307 (`create_app`), `endpoint.py` 399, `action.py` 118, `dto/boundary.py` 201. Mounted surface: **51 entries = 12 `Endpoint` + 39 `Action`, 19 slugs, ~102 routes**; 6 endpoints declare `cookie_only_methods`. **Note for that pass (22:29):** `rust/src/dto/` = 58 files / 1,250 lines, `pub mod dto;` mounted 22:27. **The crate does not build right now** — `dto/mod.rs:2` declares `query` before `src/dto/query.rs` exists (`cargo fmt` → `failed to resolve mod \`query\``) while #235 is still writing, and `src/routes.rs` is **0 bytes**. Gate claims until it stops are not evidence → corrections.md. Auth-file line counts on this line are superseded: `auth.py` 67, `user_auth.py` 222 (`wc -l`, 22:25).
- **pass 3 auth / pass 5 queues + scheduler / pass 6 realtime — CORE with INDEX:** auth-processes.md. REST: decisions.md (#8) decisions-15-28.md (#37 #38 #39) api.md desktop.md desktop-realtime.md config-identity.md framework-fit.md. **Do not start pass 5 without §4 of that chunk: no `jobs`, `failed_jobs` or `cache` table exists in the 34 migrated tables.**
- **desktop spike — CORE 24,178 B with INDEX:** desktop.md desktop-realtime.md. REST: decisions.md upgrade.md config-identity.md identity.md frontend.md.
- **security remediation — CORE 24,139 B with INDEX:** security-mcp.md security-live-db.md. REST: config-identity.md identity.md decisions.md desktop.md ladder.md.
- **upgrade / safe-keep — CORE 21,334 B with INDEX:** upgrade.md upgrade-old-model.md. REST: spike-0a.md spike-0a-alter-safekeep.md spike-0a-build-facts.md corrections-reversed.md decisions-15-28.md.
- **sizing a pass — CORE 24,612 B with INDEX:** ladder.md gap-register.md. REST: framework-fit.md python-surface.md runtime.md providers.md layers.md test-harness.md.
- **channels, media, providers — CORE 21,528 B with INDEX:** channels-media.md media-ocr.md. REST: providers.md runtime.md config-identity.md.

## REVIEW ORDER — a human reading the Rust code, morning of 6 Dec
1. **Plan:** this file → state.md → decisions.md (rows 1, 2, 3, 18, 19, 20, 23, 24) → database.md → migrations-1a.md → types-consequences.md → spike-0a.md → spike-0a-build-facts.md → upgrade.md → memory-search.md → security-live-db.md → test-harness.md → corrections.md, corrections-figures.md, corrections-reversed.md last.
2. **Code:** `rust/Cargo.toml` → `rust/rust-toolchain.toml` → `rust/build.rs` → `rust/Makefile` → `src/lib.rs` → `src/app.rs` → `src/db.rs` → `src/config/database.rs` → `database/migrations/*.rs` in timestamp order (`0001_01_01_000000_create_sessions_table.rs`, then `2026_12_02_000100` identity, `000200` configuration, `000300` conversation, `000400` memory, `000500` product, `000550` legacy_bookkeeping, `000600` search) → `database/seeders/{mod,policy,settings}.rs` → `src/models/{mod,users,thread,transcript}.rs` → `src/testing.rs` → `tests/pass_1a_acceptance.rs`.
3. **Gate:** `cd rust && make check` (fmt, clippy `-D warnings`, the 9 acceptance tests), `make migrate`, `make seed`. `~/.cargo/bin` is **not** on a non-login PATH — bare `cargo` gives `cargo: No such file or directory`; the Makefile resolves it, so invoke `make` → spike-0a-build-facts.md.
4. **Check while reading:** 38 tables; exactly 2 fts5 + 4 vec0, each companion joined by `rowid`; no `full_text()` or `db::search` (the framework refuses SQLite); the seeder converges a drifted row, idempotent at 249; nothing loads a `.dylib`.
