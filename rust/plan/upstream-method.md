# Upstream drift — MEASUREMENT METHOD, and six claims that were phantoms
LOAD-WHEN: before re-measuring drift, before citing a commit hash in the plan, or at pass 14 triage.
RELATED: upstream-drift.md (the deltas), upstream-commits.md/-b/-c (the register), corrections.md
MEASURED: 2026-12-07 11:25 CET, tip `ffa7f4fb`.

## 1. Why drift figures keep being wrong here — the mechanism
- **`dev/chalie-rust` is a linked worktree of `dev/chalie`.** `git worktree list` → both share
  **one object DB and one set of `origin/*` refs**. `.git` in `chalie-rust` is a 4 KB file, not a
  directory.
- Consequence: **another lane's `git fetch` mutates `origin/rc-1.4.0` underneath a running command
  block.** A measurement script that takes the tip in one command and the count in the next can
  straddle two states and print numbers that never co-existed. That is how the phantom figures in
  §2 were produced — not a bad awk, a torn read.
- **The branch itself is clean.** `git reflog show origin/rc-1.4.0` = **161 updates, 0
  non-fast-forwards**. `rc-1.4.0` has **never been force-pushed** as far as this clone records. Do
  not write "history was rewritten" — that hypothesis was tested and failed.
- Counts walk monotonically: `fcc229e1`→30, `ff71a926`→31, `92f213c9`→32, `2a2b5db1`→33,
  `677c3326`→**34**, `ffa7f4fb`→**36**. Any figure that pairs a tip with a count not in this
  sequence is a torn read.

## 2. Rules, derived the hard way
1. **Tip and totals in ONE command.** `git rev-list --count cf9fa264..origin/rc-1.4.0` and
   `git log -1 --format=%H origin/rc-1.4.0` must be read in the same invocation, and printed
   together — otherwise the count is not the count of the tip you recorded.
2. **Re-resolve every hash before you cite it.** `git cat-file -t <h>` → if it is not an object,
   the claim it supports has no evidence. Six hashes used earlier in this plan fail that test
   (§3) and the deletions they were said to carry are absent from the net diff.
3. **Never triage by subject line.** `696d157a`'s subject is about turn-message memory pointers;
   it carries **20,927 lines of test deletion across 82 files** — 46 % of the range's total
   deletions, the single largest thing in the drift, invisible from the log.
4. **Distinguish policy from execution.** `150ecceb` is the "tests only after a reported bug"
   policy: **8 files, +34 / −23, docs only** (`CASE-LAW.md`, `CONTRIBUTING.md`, `MANIFESTO.md`,
   `index.md`). It deleted nothing. The purge ran later, mostly in `696d157a`.
5. **Bucket by whole path, in a fixed order, and check the arithmetic closes.** An earlier
   "−2,657 tests" came from a `case` chain where `*/memory*`, `*/policy*`, `*/tools*` matched
   `backend/tests/unit/test_memory_store.py` **first**, so test deletions were filed under
   subsystems. Correct figure: **26,154 across 124 files**.
6. **Net vs gross.** Per-commit test deletions sum to **30,864** vs a net **26,154**; the 4,710
   difference is churn (a commit trims a test file, a later one deletes it). Quote net for state,
   gross only for "which commit did it".

## 3. Six claims this plan carried that are false — killed 7 Dec
| Claim | Reality |
|---|---|
| "−33,873 lines, 61 files: skills deleted (`917d84b1`)" | **No such object.** `backend/skills/`, `skills/`, `skill_sdk/`, `backend/subconscious/` = **0 files at base AND 0 at tip**; `routes.py` mentions `skill` **0 times at base**. There is no skills delta in this range. (Skill removal predates our base — `69362d98`, branch `claude/remove-skill-system-a8d20c`, is an ancestor of `cf9fa264`.) |
| "−5,468: memory v2→v3, `backend/memory/` 18 files → 5 (`e57f3790`)" | **No such object.** `backend/memory/` = **0 files at base and 0 at tip** — the directory is not in the range at all. |
| "`e4392424` vocabulary rename", "`343141c1` reverted the hand-over", "`78f58424` 1.4.2 bump", "`5526b1f7` 1.4.3 bump" | None are objects here. **Real:** 1.4.2 at **`fa8c6508`** (04 Dec), 1.4.3 at **`f64cc67b`** (06 Dec), verified by `git log -p -- VERSION`. |
| "−2,657 test deletions" | **26,154** (124 files) — see rule 5. |
| "36 commits at tip `677c3326`, +8,313/−45,656, 368 files" | Torn read. `677c3326` = **34** commits. **36** belongs to `ffa7f4fb`: 391 files, **+8,334 / −45,664**. |

## 4. What the −45,664 actually is (net, `cf9fa264` → `ffa7f4fb`)
| slice | del | share | note |
|---|---|---|---|
| `backend/tests/` | **26,154** | 57 % | 105 files net-deleted; `696d157a` alone 20,927 / 82 files |
| `frontend/` | 10,003 | 22 % | committed `dist/` bundles + the Vue rewrite |
| everything else in `backend/` | 9,507 | 21 % | of which **2,592 lines are `#` comments** (upstream's own no-comments policy) |
- **Net file deletions: 149** → 105 tests, 22 `frontend/apps`, 6 `abilities`, 4 `services`,
  4 `contracts`, 3 `api`, 2 `models`, 1 each `migrations`/`cron`/`configs`.
- **Biggest non-test, non-doc file deltas:** `message_processor.py` −700, `schema.sql` −407,
  `prompt_service.py` −373, `dispatch_service.py` −299 (56 of its removed lines are `#`),
  `models/transcript.py` −273 (72 comment, 201 other), `memory_hygiene_service.py` −264.
- **Read: the behaviour delta is a few thousand lines, not 45k.** Everything else is tests,
  bundles, and comment stripping. The one schema-shaped item is `schema.sql` 46 → 39 tables.

## 5. Verified by me, independently, 7 Dec
- All register rows resolve as ancestors of the tip: **34 + 13 + 19 hash cells, zero unresolvable**
  in `upstream-commits.md`, `-b`, `-c`. (Those three chunks are another session's — kept.)
- Seed drift `249 → 246`: base `policy_defaults.json` has **3** `question` rows, tip has **0**,
  and `rust/src/database/seeders/policy.rs` **still ships all 3** — lines **63** (`chat`),
  **146** (`external_agent`), **229** (`subconscious`). Real, tiny, pass-14 item.
- `memories` DDL at tip confirmed verbatim: `id INTEGER PRIMARY KEY AUTOINCREMENT, happened_on,
  line, body, created_at, updated_at`; `memory_keywords` + `memory_links` carry composite PKs and
  `ON DELETE CASCADE` — **the only cascades in either schema**, and no v2 model has a precedent
  for one.
- `VERSION` at tip = **1.4.3**. Base = 1.4.1.
