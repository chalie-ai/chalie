# Upstream drift — base, totals, deltas, and what v2 code now mirrors deleted v1 code
LOAD-WHEN: rebasing the port onto `rc-1.4.0`, re-measuring a count after a drift, or checking whether a plan fact describes code that no longer exists.
RELATED: upstream-commits.md · -b (11–22) · -c (23–36) · **-d (37–61)** — the 61-commit register; upstream-method.md (measurement rules + 6 retracted claims), ladder.md pass 14 + 15, decisions-15-28.md #43, state.md, corrections.md
SOURCE: §1.2 53-76 · §12.24 1151-1165 · §16.3 1439-1444 · re-measured 08 Dec 22:05

## Baseline
- Base commit **`cf9fa264`** (02 Dec 10:30, v1.4.1). Rust branch **`rc-2.0.0`**, cut from it. Remote `origin` = `github.com/chalie-ai/chalie`.
- Rule (Dylan): after each completed task, commit and push to `rc-2.0.0`. `rust/` stopped being plan-only with the first migration file.
- **Decision 33:** the port mirrors the **base**, and the catch-up is its own pass (**14**), not a rebase. Base pin exists for exactly this.
- **Measure at use, never extrapolate.** Six drift figures were carried stale in this plan before that rule was written → corrections.md.

## Drift totals, and what they actually are — re-measured 08 Dec 22:05
`git rev-list --count cf9fa264..origin/rc-1.4.0` = **61**, tip **`d700ec8c`** (08 Dec ~21:55). `git diff --shortstat` → **453 files, +10,199 / −54,215**.
**25 commits arrived since the 07 Dec measurement** (`ffa7f4fb`, 36) — **5 of them while this file was being edited** — headed by **artifacts**, then turn compaction, the `llm_call_log` reshape, thread windowing and the **on-demand thinking-trace read** (`aa177032`) → upstream-commits-d.md.
| slice | files | +/− | what it is |
|---|---|---|---|
| `backend/tests/` | 125 | +285 / **−26,455** | **49 % of all deletions.** Caused by the tests-only-after-a-reported-bug policy, but **`150ecceb` is docs-only (+34 / −23)** — the purge ran in **`696d157a`** (20,927 lines / 82 files) under an unrelated subject → upstream-method.md §2.4 |
| `backend/` excluding tests | 178 | +5,371 / −11,409 | the real behavioural + comment churn |
| `frontend/` | 137 | +4,350 / −16,145 | Vue changes plus rebuilt committed `dist/` bundles |
| `docs/` | 10 | +82 / −64 | `VOCABULARY.md` renames, `SECURITY.md` (the artifacts addition), the two policy docs |
| repo root | 2 | +2 / −1 | gitignore |
| by status: **deleted** | 172 | — | 125 of them tests |
| by status: added | 66 | — | `models/memory.py` 471, 4 memory abilities, conversion job, **4 artifact abilities + service + api**, `api/thread_page.py` |
| by status: modified | 203 | — | includes the comment-strip commits |
| by status: renamed | 11 | — | `R071`–`R098`; rename detection is why the slice rows sum to 452 against a 451 total |
- **So "−54,060" is not a code-rewrite warning.** Strip the deleted tests and the comment-only commits and the behaviour delta is a few thousand lines, concentrated in two subsystems: **memory** and, since 08 Dec, **artifacts**.
- Six commits are pure house style (`150ecceb` `63751a49` `ec31030b` `7d8a691b` `c505cb46` `fcc229e1`) and are the **upstream origin of decisions 34 and 41** — the test and comment rules Dylan imposed on the port were already being imposed on v1.

## The six deltas that matter to committed v2 code
1. **`VERSION`: 1.4.1 → 1.4.2** (`fa8c6508`, 04 Dec) **→ 1.4.3** (`f64cc67b`, 06 Dec) — and **still 1.4.3 at `d700ec8c`**: 25 commits with no release cut. `VERSION` is now a poor drift signal; count commits.
2. **`backend/schema.sql`: +51 / −407, 46 table statements → 39.** Diff by name:
   - **out (10):** `episodes`, `episodes_fts`, `episodes_vec`, `memory_graph`, `memory_graph_fts`, `memory_map`, `memory_map_cues_vec`, `data_graph_key_vec`, `data_graph_value_vec`, `lists_vec`
   - **in (3):** `memories` (`id, happened_on, line, body, created_at, updated_at`), `memory_keywords` (`memory_id, keyword`, PK composite, `REFERENCES memories(id) ON DELETE CASCADE`), `memory_links` (`from_id, to_id`, composite PK — **`from_id` CASCADEs, `to_id` does not**; verified at tip, so a deleted target leaves a dangling link and delete-ordering must re-point incoming `[[id]]` links to `replaced_by` before the row goes)
   - **upstream virtual tables are now 1 fts5 (`data_graph_fts`) + 1 vec0 (`scheduled_items_vec`).** v2 ships **2 + 4**. `memories` has **no fts5 and no vec0** — recall is keyword + link walk, with `idx_memory_keywords_keyword` and `idx_memory_links_to` doing the work. This is the shipped form of the Memory v4 bundle direction.
   - **`llm_call_log` was reshaped** by `1e0d205d` (register row 43) — new at the 56-commit tip and **invisible in a table-name diff**: **out** `type`, `channel`, `tokens_cache_read`, `tokens_cache_create`, `tokens_thinking`, `latency_ms`, `prefill_ms`, `decode_ms`; **in** `tokens_cache`; **index `idx_llm_call_log_channel` dropped**. One usage row per LLM call, three token columns. Our `models/llm_call_log.rs` and its migration carry the old wide shape → pass 2.
   - **`indexed_at` went 4 tables → 1.** Only `data_graph` keeps it; `migration_019_search_indexed_at_backfill.py` is `UPDATE data_graph SET indexed_at = datetime('now') WHERE indexed_at IS NULL AND deleted_at IS NULL` guarded by a `needed()` precondition — i.e. **upstream chose backfill, then deleted three of the four tables that needed it** → decisions-15-28.md #24.
3. **Route table: 51 registrations at base → 52 at `ffa7f4fb` → 54 at `d700ec8c`**, counted as `^from .endpoints.` / `^from .actions.` imports in `api/routes.py`: **12 `Endpoint` + 39 `Action` → 12 + 40 → 14 + 40**. Cross-checked by counting the `ROUTES` tuple entries — **54 both ways**. Delta base→tip is **`−memory/search`, `+settings/auto-archive`, `+threads/edit`, `+Artifacts("artifacts")`, `+ThinkingEndpoint("thinking")`**. `threads/queue` **still exists** at tip. `Artifacts` is a slug-level `Endpoint` with three defined methods — `get_all(page=1, limit=20)`, `post`, `delete` — and `cookie_only_methods = {get_all, post, delete}`.
   - Corrections, twice burned on this line: it read "53 = 12 + 41, delta −threads/queue" (agent-written, three wrong facts), then "52 / 19 slugs / 102 generated routes at base → 18 / 104 at tip". **The generated-route figure is not reproducible from `routes.py` and is withdrawn**; the verifiable measure is registrations by import package, plus method counts inside each endpoint file.
4. **Policy seed: 249 → 246 → 261 triples; distinct permissions 83 → 82 → 87.** `cb8eabef` deleted the three `question` rows (`chat`, `external_agent`, `subconscious`, all `allow`); **artifacts (`b4584765`) added 15 triples over 5 new permissions — `artifact_modify.{delete,set_private,set_public}`, `artifact_search.{glob,grep}`**. **DONE 08 Dec** — `database/seeders/policy.rs` is re-cut to the tip: **−3 `question` rows, +15 artifact triples, and 2 setting flips** (`chat/bash.modify_file` and `chat/bash.web_fetch`, `ask → allow`, from `409b822e`, which `9cf2fdc1` did **not** revert). Our seed is now **261 triples / 87 perms with a set-difference of zero** against `backend/abilities/assets/policy_defaults.json`, and `POLICY_SEED_VERSION` is **`1.4.1-1` → `1.4.3-1`** so an already-seeded dev DB re-converges on boot. The **43 `external_agent` denies are unaffected** — every number in §12.25 / security-live-db.md still holds.
5. **`backend/migrations/`: 24 files at tip. Deleted since base: `migration_013_rebuild_episodes_fts.py`, `migration_017_llm_call_log_timings.py`, `migration_018_usage_type_foreground_background.py`** — the last two new at this tip, both undone by the `llm_call_log` reshape. Edited: `015`, `019`, `runner.py`. Reinforces the standing rule: **port none of the ledger steps** — v2's migrations run forward from a fresh schema → upgrade.md.
6. **Three HTTP-layer behaviours new at this tip, none in v2 yet.** `7cbafcd2` compresses JSON responses (zstd/brotli/gzip by `Accept-Encoding`, non-JSON untouched); `7c91ca48` puts **`private, max-age=604800, must-revalidate` on image previews only** and strips 14 lines of unconditional no-cache; `aa177032` splits thinking traces out of the thread read into `GET /api/thinking/<transcript_id>` returning `ThinkingTraces { transcript_id, traces }`, the thread row carrying only **count / duration_ms / tokens**. `transcript_thinking` itself is unchanged at the tip (`id, transcript_id CASCADE, thinking_trace, duration_ms, tokens`) — this is a **read-shape** change, and our `dto/contract/message.rs` carries `thinking: Option<Thinking>` inline, i.e. the old shape → pass 1B + 2.
7. **A reap v1 has and v2 does not.** `policy_manager.apply_seed()` calls `Policy.delete_unseeded(seed_permissions)`, which deletes policy rows whose permission is no longer in the seed. Our seeder only upserts — so the 3 `question` rows just removed **stay in any existing v2 dev DB forever**, and a permission removed upstream would keep its old setting. Gap for pass 1A/4: add a `DELETE ... WHERE permission NOT IN (seed)` guarded by the seed version, or accept stale rows on a store that has no installs yet.

8. **A user-facing surface with no data layer: artifacts.** `services/artifact_service.py:27` — "Filesystem store for artifacts: `data/artifacts/<visibility>/<name>.html`". Name guard `^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$`, `.html` suffix, visibility `private` | `public`. **No table, no migration** — the port is a file store, a path guard and 3 routes. Backend **13 files / 745 lines**, FE **17 source files** ex `dist/` → ladder **pass 15**. Measured at the tip, method by method: `get_all(page=1, limit=20)` pages **in memory over a full `list_all()` sorted by mtime desc**; `post(id, visibility)` and `delete(id)` raise `NotFoundError` on a miss, `delete` returns 204; `cookie_only_methods = {get_all, post, delete}`; `create_if_missing` renders `artifact_template.html` via `string.Template` with `title=name`; a visibility change is **`os.replace`**, not a copy; the name guard is a `fullmatch` with `.html` stripped then re-added.

### v1-map re-baseline, 08 Dec 22:05
`v1-map-http.md` + `v1-map-data.md` cite **162 distinct v1 paths**. Re-checked against `origin/rc-1.4.0`, resolving every short form against the tip tree: **5 are truly gone** — `backend/api/actions/memory/search.py`, `backend/api/response/memory.py`, `backend/models/memory_map.py`, `backend/models/episode.py`, `backend/abilities/save_map.py`. All five are memory-layer, all five were already condemned by decision 20 / Memory v4, and **no http-layer citation broke**. `preview.py` and `transcribe.py` looked gone and are not — they are short forms of `actions/files/preview.py` and `actions/voice/transcribe.py`, both alive at the tip. **New at the tip with no v2 counterpart:** the 13 artifact files, `api/thread_page.py`, `api/endpoints/thinking.py`, `api/response/thinking.py`.

## v2 code that mirrors code upstream no longer has
Measured by diffing the 33 tables our migrations create, and grepping `rust/` (excluding `target/`), against `origin/rc-1.4.0`.
| v2 artefact (committed) | upstream status | cost at pass 14 |
|---|---|---|
| `database/migrations/2026_12_02_000400_create_memory_tables.rs` → `episodes`, `memory_graph`, `memory_map` | all three **tables deleted** | drop 3 tables + their `models/*.rs` (all 3 mounted, 33 models total) |
| `2026_12_02_000600_create_search_tables.rs` → `memory_graph_fts`, `data_graph_key_vec`, `data_graph_value_vec`, `memory_map_cues_vec` | all four **deleted** | 6 virtual parents → **2**; 24 shadow objects fall to ~8 |
| `src/http/actions/memory.rs` + `src/dto/{query,response}/memory.rs` + the `/memory` group in `src/routes.rs:62` | route `memory/search` **deleted** with `services/memory_recall_service.py` | delete 1 route, 1 action, 2 DTO files |
| `seeders/policy.rs` — the 3 `question` triples, `chat/bash.modify_file`, `chat/bash.web_fetch` | rows **deleted** from the seed, 2 settings flipped to `allow` | **CLOSED 08 Dec** — seed re-cut to **261 / 87**, zero set-difference vs the tip, `POLICY_SEED_VERSION` `1.4.1-1` → `1.4.3-1`. Residual gap: v2 has no `delete_unseeded` reap, see §7 |
| `models/user_synthesis.rs` | `services/user_synthesis_generator.py` **rewritten** (+79/−76) to use the memory tools | re-check before pass 8 |
| nothing yet for `memories`, `memory_keywords`, `memory_links` | **the actual v1 store** | new migration + 3 models + 4 abilities + 1 cron job |
| `models/llm_call_log.rs` + its migration — wide shape: `type`, `channel`, `tokens_cache_read/create/thinking`, `latency_ms`, `prefill_ms`, `decode_ms`, `idx_llm_call_log_channel` | table alive, **columns reshaped** by `1e0d205d` to tokens in/out/cache | drop 7 columns + 1 index and the foreground/background split → pass 2 |
- Verified **not** stale: `episodes_fts`, `episodes_vec`, `lists_vec` — decision 20 deleted those three on 5 Dec and **upstream independently deleted the same three** six days later. The decision is validated, not just convenient.
- The dead bookkeeping trio (`database_lineage`, `schema_migrations`, `schema_version`) is already out of v2, dropped in `2b5de4b1`; upstream still uses all three, which is fine — decision 18 option D removed the model they served.

## Pass impact
v2 side, re-measured at `efc3bcf0`: **141 `.rs` files / 8,796 lines · 110 route registrations (59 get / 40 post / 9 delete / 2 put) · 144 handler fns · 40 still `501` · 9 migration files**.

| pass | state | drift exposure |
|---|---|---|
| 1A migrations + seeders | **committed** | **high, was medium** — 3 tables + 4 virtual objects stale; the seed is **−3 / +15** rows, not just −3; and the **`llm_call_log` column set** is stale. Memory-lane migration must be re-cut → decision 43 |
| 1B routes + DTOs | **committed**, 110 routes / 40 stubs | **medium, was low** — 1 route to delete, 2 actions to add, **plus a whole `artifacts` endpoint (3 routes) with request + response DTOs**. `endpoint.py`, `action.py`, `auth.py`, `user_auth.py`, `registry.py` still untouched by all 56 commits |
| 2 models (33) | **committed** | **high, was medium** — 3 models mirror deleted tables, and `llm_call_log` mirrors a reshaped one |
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
