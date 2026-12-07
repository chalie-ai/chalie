# Upstream drift — base, totals, deltas, and what v2 code now mirrors deleted v1 code
LOAD-WHEN: rebasing the port onto `rc-1.4.0`, re-measuring a count after a drift, or checking whether a plan fact describes code that no longer exists.
RELATED: upstream-commits.md · upstream-commits-b.md · upstream-commits-c.md (the 36-commit register), upstream-method.md (measurement rules + 6 retracted claims), ladder.md pass 14, decisions-15-28.md #43, state.md, corrections.md
SOURCE: §1.2 53-76 · §12.24 1151-1165 · §16.3 1439-1444 · re-measured 07 Dec 10:50

## Baseline
- Base commit **`cf9fa264`** (02 Dec 10:30, v1.4.1). Rust branch **`rc-2.0.0`**, cut from it. Remote `origin` = `github.com/chalie-ai/chalie`.
- Rule (Dylan): after each completed task, commit and push to `rc-2.0.0`. `rust/` stopped being plan-only with the first migration file.
- **Decision 33:** the port mirrors the **base**, and the catch-up is its own pass (**14**), not a rebase. Base pin exists for exactly this.
- **Measure at use, never extrapolate.** Six drift figures were carried stale in this plan before that rule was written → corrections.md.

## Drift totals, and what they actually are — re-measured 07 Dec 10:50
`git rev-list --count cf9fa264..origin/rc-1.4.0` = **36**, tip **`ffa7f4fb`** (07 Dec 09:38). `git diff --shortstat` → **391 files, +8,334 / −45,664**.
| slice | files | +/− | what it is |
|---|---|---|---|
| `backend/tests/` | 124 | +283 / **−26,154** | **57 % of all deletions.** Caused by the tests-only-after-a-reported-bug policy, but **`150ecceb` is docs-only (+34 / −23)** — the purge ran in **`696d157a`** (20,927 lines / 82 files, 46 % of the range) under an unrelated subject → upstream-method.md §2.4 |
| `backend/` excluding tests | 149 | +4,078 / −9,448 | the real behavioural + comment churn |
| `frontend/` | 107 | +3,897 / −10,003 | Vue changes plus rebuilt committed `dist/` bundles |
| `docs/` + repo root | 9 | +74 / −58 | `VOCABULARY.md` renames, the two policy docs, gitignore |
| by status: **deleted** | 149 | — / −34,754 | 124 of them tests |
| by status: added | 44 | +4,794 / — | `models/memory.py` 471, 4 memory abilities, conversion job |
| by status: modified | 186 | +3,520 / −10,890 | includes 6 comment-strip commits, ~11,000 lines of it |
- **So "−45,664" is not a code-rewrite warning.** Strip the deleted tests and the comment-only commits and the behaviour delta is a few thousand lines, concentrated in one subsystem: memory.
- Six commits are pure house style (`150ecceb` `63751a49` `ec31030b` `7d8a691b` `c505cb46` `fcc229e1`) and are the **upstream origin of decisions 34 and 41** — the test and comment rules Dylan imposed on the port were already being imposed on v1.

## The five deltas that matter to committed v2 code
1. **`VERSION`: 1.4.1 → 1.4.2** (`fa8c6508`, 04 Dec) **→ 1.4.3** (`f64cc67b`, 06 Dec). Two releases of drift, not one.
2. **`backend/schema.sql`: +51 / −407, 46 table statements → 39.** Diff by name:
   - **out (10):** `episodes`, `episodes_fts`, `episodes_vec`, `memory_graph`, `memory_graph_fts`, `memory_map`, `memory_map_cues_vec`, `data_graph_key_vec`, `data_graph_value_vec`, `lists_vec`
   - **in (3):** `memories` (`id, happened_on, line, body, created_at, updated_at`), `memory_keywords` (`memory_id, keyword`, PK composite, `REFERENCES memories(id) ON DELETE CASCADE`), `memory_links` (`from_id, to_id`, composite PK, CASCADE)
   - **upstream virtual tables are now 1 fts5 (`data_graph_fts`) + 1 vec0 (`scheduled_items_vec`).** v2 ships **2 + 4**. `memories` has **no fts5 and no vec0** — recall is keyword + link walk, with `idx_memory_keywords_keyword` and `idx_memory_links_to` doing the work. This is the shipped form of the Memory v4 bundle direction.
   - **`indexed_at` went 4 tables → 1.** Only `data_graph` keeps it; `migration_019_search_indexed_at_backfill.py` is `UPDATE data_graph SET indexed_at = datetime('now') WHERE indexed_at IS NULL AND deleted_at IS NULL` guarded by a `needed()` precondition — i.e. **upstream chose backfill, then deleted three of the four tables that needed it** → decisions-15-28.md #24.
3. **Route table: 51 entries / 19 slugs / 102 generated routes at base → 52 / 18 / 104 at tip.** Classified by import package: **12 `Endpoint` + 39 `Action` at base, 12 + 40 at tip.** The whole delta is **`−memory/search`, `+settings/auto-archive`, `+threads/edit`**. `threads/queue` **still exists** at tip.
   - Correction: this chunk previously recorded tip as "53 = 12 + 41, same 19 slugs, delta +auto_archive +threads/edit −threads/queue" — three wrong facts, written by an agent session. Measured properly now → corrections.md.
4. **Policy seed: 249 triples → 246.** `cb8eabef` deleted the three `question` rows (`chat`, `external_agent`, `subconscious`, all `allow`). Distinct permissions 83 → 82. Verified independently: base JSON **3**, tip **0**, and our seeder still ships all three at `src/database/seeders/policy.rs` lines **63 / 146 / 229**. The **43 `external_agent` denies are unaffected** — every number in §12.25 / security-live-db.md still holds.
5. **`backend/migrations/`: `migration_013_rebuild_episodes_fts.py` deleted, `015` and `019` edited, `runner.py` comment-stripped.** Reinforces the standing rule: **port none of the 26 ledger steps** — v2's migrations run forward from a fresh schema → upgrade.md.

## v2 code that mirrors code upstream no longer has
Measured by diffing the 33 tables our migrations create, and grepping `rust/` (excluding `target/`), against `origin/rc-1.4.0`.
| v2 artefact (committed) | upstream status | cost at pass 14 |
|---|---|---|
| `database/migrations/2026_12_02_000400_create_memory_tables.rs` → `episodes`, `memory_graph`, `memory_map` | all three **tables deleted** | drop 3 tables + their `models/*.rs` (all 3 mounted, 33 models total) |
| `2026_12_02_000600_create_search_tables.rs` → `memory_graph_fts`, `data_graph_key_vec`, `data_graph_value_vec`, `memory_map_cues_vec` | all four **deleted** | 6 virtual parents → **2**; 24 shadow objects fall to ~8 |
| `src/http/actions/memory.rs` + `src/dto/{query,response}/memory.rs` + the `/memory` group in `src/routes.rs:62` | route `memory/search` **deleted** with `services/memory_recall_service.py` | delete 1 route, 1 action, 2 DTO files |
| `seeders/policy.rs:63, :146, :229` — the 3 `question` triples | rows **deleted** from the seed | 249 → 246 |
| `models/user_synthesis.rs` | `services/user_synthesis_generator.py` **rewritten** (+79/−76) to use the memory tools | re-check before pass 8 |
| nothing yet for `memories`, `memory_keywords`, `memory_links` | **the actual v1 store** | new migration + 3 models + 4 abilities + 1 cron job |
- Verified **not** stale: `episodes_fts`, `episodes_vec`, `lists_vec` — decision 20 deleted those three on 5 Dec and **upstream independently deleted the same three** six days later. The decision is validated, not just convenient.
- The dead bookkeeping trio (`database_lineage`, `schema_migrations`, `schema_version`) is already out of v2, dropped in `2b5de4b1`; upstream still uses all three, which is fine — decision 18 option D removed the model they served.

## Pass impact
| pass | state | drift exposure |
|---|---|---|
| 1A migrations + seeders | **committed** | **medium** — 3 tables + 4 virtual objects stale, 3 seed rows stale. Memory-lane migration must be re-cut → decision 43 |
| 1B routes + DTOs | **committed**, 108 registrations, 98 stubs | **low** — 1 route to delete, 2 to add. `endpoint.py`, `action.py`, `auth.py`, `user_auth.py`, `registry.py` untouched by all 36 commits |
| 2 models (33) | **committed** | **medium** — 3 models mirror deleted tables |
| 3 auth | **committed** | **none** — no auth file moved |
| 4 config | not started | **now material** — `c0e96053` (empty profile slot), `677c3326` (tool limits in the prompt), `df9a2a26` (per-channel step caps). `backend/configs/channels/` is touched by **11 of the 36 commits** (`54800b0a` `df9a2a26` `f64cc67b` `63751a49` `ec31030b` `f67f9343` `696d157a` `3b7fb2e7` `4eb98d51` `bba8cdac` `677c3326`), `backend/configs/` overall by 12 — diff that directory before sizing pass 4 |
| 5 queues + scheduler | unblocked, not started | **high** — `fa8c6508` hourly auto-archive, `4eb98d51`/`bba8cdac`/`08e76855` nightly run, `d3db2f48`/`2a2b5db1` idle fold, `ff71a926` deletes the 90-day purge job. v1 `cron/` moved **8 files / 591 lines → 10 files / 629 lines**: **added** `jobs/auto_archive.py`, `jobs/idle_compaction.py`, `jobs/memory_conversion.py`; **deleted `jobs/garbage_collection.py`** (the 90-day history purge — so it has no v2 port target, and its removal is why pass 14 must not re-add it); modified `__init__.py`, `jobs/memory_hygiene.py` |
| 6 broadcasting | not started | **low** — no websocket file in the churn list |
| 7 providers | not started | **medium, all additive** — `2b4d7f27` 10×/512 s backoff, `2241ab8f` 30-min hard cap, `54800b0a` compaction interplay |
| 8 memory + search | not started | **total re-baseline** — the pass now ports a store that does not exist in the plan's own documents. Read the register rows for the 13 memory commits — **rows 10, 12, 15, 18, 21, 22, 23, 26, 28, 31, 34, 35, 36** across upstream-commits.md / -b / -c — before writing anything → memory-search.md, memory-sync.md |
| FE / decision 10 | Vue SPA locked | **the SPA moved hard** — 107 files, new routes, ring, archiving UI, pop-out transcripts, plain-text question cards. The "rewrite ~16,000 lines of client specs" figure is measured against base, not tip |

## Port-forward procedure
0. **Read `upstream-method.md` first.** This worktree shares one object DB with `dev/chalie`, so a concurrent lane's fetch can tear a multi-command measurement; six hashes used in this plan resolved to nothing. Take tip + count in **one** command.
1. `git fetch origin && git rev-list --count cf9fa264..origin/rc-1.4.0` — re-measure, don't trust this file.
2. Re-cut the five deltas: `VERSION`, `schema.sql` table-name diff, `ROUTES` parse (classify by import package), `policy_defaults.json` triple count, `backend/migrations/` name-status.
3. Diff **only** the subsystems whose pass is in flight — `backend/api/` for 1B, `backend/models/` + `schema.sql` for 2, `configs/` for 4, `cron/` for 5.
4. Append the new commits to the register chunks with `files +/−`, the one-line substance and the pass tag.
5. Update `ladder.md` pass 14, `state.md` counts, `corrections.md` if a plan number dies.

## Provenance warnings, from the ops audit
- **`/Users/dylangrech/dev/chalie` is NOT the baseline.** That working copy was 42 commits behind `cf9fa264` and dirty; **580 files differ** from the base (+21,100 / −30,395). Every audit number in this plan is taken at `cf9fa264` via `git show` / a worktree — never from that directory.
- **Live DB is `chalie-1.4.3.sqlite`**, not 1.4.1 — 1.4.1 and 1.4.2 are dead files untouched since 4–5 Dec. Any "fix applied to 1.4.1" edits a database nothing reads.
- Test volume at base was **211 files / 821 defs / 42,013 LOC**. After `150ecceb` and the batch that follows it, that inventory is a historical artefact, not a port target.
