# Upstream drift — the base, every commit since it, and the branch rule
LOAD-WHEN: rebasing the port onto `rc-1.4.0`, re-measuring a count after a drift, or checking whether a plan fact describes code that no longer exists.
RELATED: state.md, python-surface.md, ladder.md, upgrade.md, corrections.md
SOURCE: §1.2 53-76 · §12.24 1151-1165 · §16.3 1439-1444

## Baseline
- Base commit: **`cf9fa264`** (v1.4.0). Rust branch: **`rc-2.0.0`**, cut from that base. Remote `origin` = `github.com/chalie-ai/chalie`.
- `rust-v2-port` was the working branch while `rust/` was plan-only; **`rc-2.0.0` is the branch the Rust code lands on**, and `rust/` stops being plan-only with the first migration file.
- Commit rule (Dylan): **after each completed task, commit and push to `rc-2.0.0`.**
- Port-forward procedure (the 5 steps to re-apply after a drift) → state.md.

## Drift log against the base
| Checked | `origin/rc-1.4.0` tip | Commits since `cf9fa264` | Effect on pass 1 |
|---|---|---|---|
| 2026-12-02 15:38 | `cf9fa264` | 0 | base |
| 2026-12-03 00:15 | `912e29a3` — 23:00, v1.4.1 | **1** | **none** |
| 2026-12-03 06:41 | `912e29a3` | **1** | **none** |
| 2026-12-03 11:50 | `912e29a3` | **1** | **none** |
| 2026-12-03 19:00 | `28fb4838` — 15:28 | 2 | none on 1A/1B. First backend drift — hits pass 7 (§12.24 below) |
| **2026-12-04 08:00** | **`2b4d7f27`** — 19:02 CET | **3** | **none on 1A/1B. Second backend drift — hits pass 8 / decision 16 → python-surface.md §12.26** |
| **2026-12-05** | **`2539f69e`** | **7** | see "5 Dec re-measure" below |
| **2026-12-06 20:07** | **`bba8cdac`** | **23** | **`VERSION` is now 1.4.3**, base was 1.4.1. Cumulative **338 files, +9,365 / −37,810**. Memory store rewritten; two house-style policies. **`api/` churn is only 12 files, +184 / −44 → pass 1B's contract layer is unaffected, controller tranches and pass 8 are exposed** → decision 33 |
- The four-check streak of no drift ended at 19:00: `origin/rc-1.4.0` moved `912e29a3` → **`28fb4838`** — two commits behind base. Cumulative at that check: **29 files, 1,048 insertions, 642 deletions.**
- First commit frontend-only; second is the **first backend commit since branching** — lands inside §12.16's pass-7 scope, not pass 1. No schema change, no migration, no controller moved: **pass 1A and 1B still unaffected and no rebase is forced.**

## Commit anatomy
- **`912e29a3` — read-aloud player rework.** 26 files, every one under `frontend/apps/interface/`: four Vue components, one composable, one util, two specs, a rebuilt `dist/`. Zero backend files, zero migrations, zero controllers, zero schema change; `cf9fa264` is a clean ancestor of it.
  - Worth recording because the drift was entirely frontend for four checks running: the Vue packages are still moving underneath §12.3 → frontend.md, and their built `dist/` is committed to the repo and re-hashed on every release build. That is the tree Flask serves with `immutable` one-year caching, so **the Rust asset server takes over a committed, content-hashed `dist/`, not a build step.**
- **`28fb4838` — first backend drift, aimed at pass 7.** Three files, 230 insertions / 68 deletions: `backend/services/turn_handover_service.py` (+106), `backend/services/transcript_service.py` (9), `backend/tests/test_turn_handover.py` (+183). Detail below (§12.24).
- **`2b4d7f27` — the provider retry policy, aimed at pass 8.** Two files, 76 insertions / 16 deletions: `backend/controllers/message_processor.py` (+78) and `backend/tests/conftest.py` (+14).
  - A failed provider send is now retried **10 times**, waiting 1 s and then doubling each time up to **512 s — about 17 minutes in all**. Before: 3 back-to-back attempts that all failed "within a fraction of a second whenever the model server was restarting or briefly down", and turns — subagents above all — crashed.
  - A Stop or cancel during a wait now ends the turn within a second instead of after the wait.
  - Cumulative drift past base at that check: **3 commits, 31 files, 1,124 insertions, 658 deletions.** Still no schema, no migration, no HTTP route — pass 1A and 1B remain unaffected and no rebase is forced. Substance → python-surface.md §12.26.

## §12.24 The first backend drift, and it lands inside §12.16
- `28fb4838`, Dylan, 15:28 on 3 Dec. Three files as above.
- **What changed.** A mid-turn hand-over is now assembled only from what the turn's last request already carried — that thread's history above the compaction point, this exchange's replies and tool results, its input, and the hand-over it is already carrying. Earlier turns on the channel stay out, "since folding them is the history compactor's job".
- The stated invariant is the valuable part: a hand-over **"can therefore never be larger than a request the provider just accepted"**. Previously it read every row and tool result of the whole turn, including already-compacted work, and "reached nearly double the context window".
- **Consequences:**
  - Pass 7's hand-over spec must be written against the new shape, not the base: §12.16 describes the turn loop as it stood at `cf9fa264` and the compaction story inside it has moved. Do not port the old algorithm and then fix it.
  - **Port the invariant, not just the code** — "never emit a context larger than one the provider just accepted" is a correctness property worth writing as a test in Rust. Third distinct place this audit trail met context growth: the poisoned long-running thread and the two container OOM kills are the same failure class from the operations side.
  - The test file grew 183 lines in the same commit, so §12.17's test-port count is already stale → python-surface.md. Re-measure at every rebase, as §1 says.
  - Pass 1A and 1B still unaffected: no schema, no migration, no controller.

## 5 Dec re-measure (§16.3)
- `origin/rc-1.4.0` is now **7 commits** past base; newest **`2539f69e`** — the local `scratchpad/` folder is gitignored, so its notes, logs and database copies can never be staged.
- **Cumulative diff, re-measured 5 Dec 12:55:** `git diff --shortstat cf9fa264 origin/rc-1.4.0` → **154 files changed, 8,124 insertions(+), 2,633 deletions(-)**. The figure carried in §16.3 of the monolith ("66 files, +2,225 / −1,562") was **wrong** — a partial count, not the base-to-tip diff. corrections.md carries the row.
- `git rev-list --count cf9fa264..origin/rc-1.4.0` = **7**: `912e29a3` read-aloud player · `28fb4838` bounded mid-turn hand-over · `2b4d7f27` provider retry policy · `54800b0a` **thread compaction replaces turn hand-over** (deletes `turn_handover_service.py` (193), adds `turn_compaction_service.py` (215) + `abilities/thread_compaction.py`; `message_processor.py` +223; tests +552/−396; renames "history compactor" → "thread compaction" including the stored tool name, across `docs/VOCABULARY.md`) · `eda619ad` cross-thread messaging · `fa8c6508` context-window ring + thread archiving · `2539f69e` scratchpad gitignore.
- The batch also adds: the context-window ring and thread archiving (**`fa8c6508`**), cross-thread messaging (**`eda619ad`**), thread compaction replacing turn hand-over (**`54800b0a`**), the 10-retry / ~17-minute provider backoff (**`2b4d7f27`**), the bounded mid-turn hand-over (**`28fb4838`**) and the read-aloud player row (**`912e29a3`**).
- **Everything in this plan describing hand-over and compaction still describes deleted code.** Any hand-over/compaction fact in python-surface.md §12.16 or → ladder.md pass 7 is pre-`54800b0a`.

## Two provenance facts, from the ops audit
- **The local `rc-1.4.0` working copy in `/Users/dylangrech/dev/chalie` is still at `3b0554a0` (v1.4.0) and is dirty** — `M backend/services/memory_step_service.py`, `M backend/services/prompt_service.py`, `?? backend/services/llm_clients/strata.py` (38 lines, raises `ImportError` on import, decision 15 → decisions.md), plus an empty `c1.txt` and a `scratchpad/`.
- **580 files differ between that tree and our base** (+21,100 / −30,395), `backend/tests` alone by 113. Any measurement taken from that directory is not a measurement of the baseline: all audit numbers in this plan are taken at `cf9fa264` — either from the worktree or from `git archive`.
- **Test volume grew after the base.** On-disk tree: 228 test files / 957 defs / 54,081 test LOC. At `cf9fa264`: **211 / 821 / 42,013**. The suite added ~10k lines between the two. Re-measure it on every rebase, alongside the schema and route inventories.

## 6 Dec re-measure — drift quadrupled, and it is mostly deletion
- `git rev-list --left-right --count cf9fa264...origin/rc-1.4.0` → **0 / 23**. `git diff --shortstat` → **338 files, +9,365 / −37,810**. My "7 commits" from 5 Dec was already 16 commits stale when I repeated it in three places.
- `git show cf9fa264:VERSION` = **1.4.1**; `git show origin/rc-1.4.0:VERSION` = **1.4.3**. Two releases of drift since the port branched.
- The negative half dominates and it is deliberate. `150ecceb`: tests are written **only after a bug is reported** — one test per reported bug, marked with the report date; checks made while building are deleted before the commit; a third party's behaviour gets no test; review deletes tests rather than rewriting or skipping them. `7d8a691b`, `ec31030b`, `63751a49`, `696d157a`, `f67f9343`, `2241ab8f` all strip prose comments and docstrings under a stated **no-comments policy**, keeping only short class docs and "Invoked by" notes. → decision 34.
- **The memory store was rewritten, not extended.** `f64cc67b` adds dated one-line memories with a terse body, ≤8 keywords, validated `[[id]]` links, and three internal tools (search by keyword / read one with links both ways / save or rewrite), plus a one-time background conversion of the previous release's facts and episodes. `696d157a` replaces turn-start auto-recall with **index-first keyword pointers** (whole-word match against the store's own keywords, ≤3 per keyword, 24 in all) and removes the post-turn background memory pass. `4eb98d51` adds the 04:00 nightly capture plus a tidy agent with a guarded delete tool, and states the **old fact and episode stores are no longer tidied**. `bba8cdac` rebuilds the profile nightly using search and read instead of the recall tool. Every memory/search section of this plan now describes code that no longer exists upstream → memory-search.md needs a re-baseline pass.
- Behaviour the Rust port must match rather than merely carry: `2241ab8f` a provider call hangs no past **30 minutes** and fails with its own error instead of being resent (same limit on the vision check, the Test button and Gemini's context-window lookup); `808e8aac` every content read stops at **5,000 chars** not 20,000, nothing is clipped — oversized content is saved to a file and re-read in chunks — and **a file must have been read since its last change before it can be written**; `3b7fb2e7` an MCP external-agent exchange **no longer opens a chat thread**, it stays on the agent's own channel, the loop-the-person-in option is gone and the stale argument is ignored (directly relevant to decisions 21/25); `cb8eabef` the question tool has **no policy row at all** and existing question rows are dropped on next start; `df9a2a26` a channel can cap steps per turn and past the cap the turn crashes loudly (500 for the profile builder and nightly pass, after one run made 751 distinct calls in 80 minutes); `f67f9343` one file edit carries a **list** of changes to one file applied in order, and a compaction refused for length drops its oldest tool call and retries.
- **Route table re-measured at both refs**, each entry classified by the package its class is imported from (`api/endpoints/` vs `api/actions/`) rather than by class-name guess: at `cf9fa264` **51 mounted entries = 12 `Endpoint` + 39 `Action`**, **19 slugs**, ~102 generated routes. At `origin/rc-1.4.0` **53 = 12 + 41**, same 19 slugs. The entire delta is `+settings/auto_archive`, `+threads/edit`, `−threads/queue`.
- **`api/` churn across all 23 commits: 12 files, +184 / −44.** `endpoint.py` (399), `action.py` (118), `auth.py` (61), `user_auth.py` (215), `api/__init__.py` (307) and `dto/boundary.py` (201) are **untouched by the drift**, so pass 1B's envelope / error / auth-middleware / health layer can be ported from the base without waiting on decision 33.
