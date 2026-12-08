# Upstream commit register D — 07 Dec → 08 Dec 22:0x (rows 37–61 of 61)
LOAD-WHEN: pass 14, or when a fact about artifacts, turn compaction, the usage-row shape, thread windowing or the shell-allowance prompts needs its origin commit.
RELATED: upstream-commits.md (rows 1–10 + buckets), -b (11–22), -c (23–36), upstream-drift.md (deltas + pass impact), ladder.md pass 14 + 15
MEASURED: 2026-12-08 22:05, tip **`d700ec8c`**. `git rev-list --count cf9fa264..origin/rc-1.4.0` = **61**. **25 rows here.** `VERSION` did **not** move — still **1.4.3** across all 25. Upstream moved **5 commits in the 55 minutes this register was being written** — measure at use, never carry.

## Register (continues)
| # | commit | date | files +/− | what landed | pass |
|---|---|---|---|---|---|
| 37 | `3055a446` | 07 Dec | 15 +191/−457 | a turn that reaches its context limit folds its steps into one **`turn_compaction`** tool call answered by the summary, sent as `## Turn Compaction` with a line not to repeat findings | RT, 8 |
| 38 | `82858548` | 07 Dec | 3 +41/−87 | an outside agent's system prompt opens "The user is an external agent. This conversation is about: `<project>`." and names Chalie **an executive assistant**, not the agent itself | 4, RT |
| 39 | `e5471495` | 07 Dec | 4 +28/−34 | a turn compaction sends **only the tool calls**, one line per call, no task section; the turn's first message is still in context after the fold | RT, 8 |
| 40 | `bb5fed9f` | 07 Dec | 13 +220/−411 | `turn_compaction` is **a tool like any other**: dispatched by the processor between steps, runs the normal dispatch path, result stored in `tool_calls` | RT, 1B, 2 |
| 41 | `494d15df` | 07 Dec | 6 +20/−20 | a subagent whose last step messaged its caller still counts as **waiting** when a compaction runs right after that step; the turn's last call is read from the model's own context | RT |
| 42 | `c2c669b4` | 07 Dec | 42 +722/−5105 | while a thread compacts, its usage circle becomes an animated loader reading "compacting…"; FE plus a large backend strip | FE |
| 43 | `1e0d205d` | 07 Dec | 27 +94/−892 | **every LLM call writes one usage row** — tokens in/out/cache: chat, subagents and compaction as before, plus the vision probe, the provider connection test and the rest. Touches `schema.sql` and `migrations/`; deletes `migration_017_llm_call_log_timings.py` and `migration_018_usage_type_foreground_background.py` | **1A, 2** |
| 44 | `044648c9` | 07 Dec | 32 +852/−1455 | a question Chalie asks renders **only in the thread that asked it**, above that thread's message box; the home box and the Brain no longer show it | FE, 1B |
| 45 | `3347927a` | 07 Dec | 25 +746/−2068 | opening a thread loads only its **newest 20 exchanges** (a person's message and every row answering it) instead of every message; new `api/thread_page.py` | **1B**, FE |
| 46 | `27d0878a` | 08 Dec | 16 +94/−198 | the **`read` tool takes `offset` + `length` by character**, not by line, so a requested part is never refused for breaching the 5,000-char cap | 4, RT |
| 47 | `dfff1caf` | 08 Dec | 1 +2 | the coding subagent keeps a terse reference sheet of files it read in a scratchpad, so after compaction it re-reads the sheet not whole files | 4 |
| 48 | `32411806` | 08 Dec | 1 +1/−1 | three typos fixed in that reference-sheet instruction | 4 |
| 49 | `31880602` | 08 Dec | 6 +30/−27 | every agent that can reach the shell (main chat, subtasks, scheduled tasks, coding / web-search / web-browse helpers) is told it may use it for quick grep/glob lookups | 4, RT |
| 50 | `ec61cc85` | 08 Dec | 1 −2 | **the reference sheet is dropped** — rows 47–48 net to zero. Nothing to port | — |
| 51 | `b4584765` | 08 Dec | **56 +2036/−916** | **artifacts.** A helper builds one self-contained HTML page per name from a blank page that already loads Bootstrap + Open Sans; CRUD; private/public switch; a per-artifact address; sandboxed serving; chat card + drawer. Backend 13 files / **745 lines** (4 abilities 387, service 103, api 82, channel 65, 3 param bags 92, template 16); FE **17 source files** ex `dist/`; also edits `message_processor`, `file_mapper_service`, `policy_manager`, `prompt_service`, `_delegate`, `code_agent` channel, both enums, `routes.py`; `docs/SECURITY.md` + `VOCABULARY.md` | **15** (new) |
| 52 | `fd972f59` | 08 Dec | 1 −56 | reading a **local HTML file returns its source** instead of extracted page text, so an agent can read the page it is editing; a new artifact starts from the template page | 4, RT |
| 53 | `f629f09c` | 08 Dec | 12 +18/−18 | Escape on an open artifact preview closes **only the preview**, not the thread behind it; chat bundle rebuilt | FE |
| 54 | `d190e1e4` | 08 Dec | 1 +5/−2 | the artifact helper is told its page must stay in one file but **may use public libraries from their official CDNs** when they save code | 4, 15 |
| 55 | `409b822e` | 08 Dec | 1 +5/−5 | on a new install **every shell command from the chat and its helpers is allowed by default**, so artifact/coding agents run without asking | 4, RT |
| 56 | `9cf2fdc1` | 08 Dec | 1 +3/−3 | …then pulled back: commands that **chain several steps, install software, or run something fetched from the web ask**; only file changes, reads and web fetches from the chat are allowed without asking on a new install | 4, RT |
| 57 | `7cbafcd2` | 08 Dec | 2 +5/−0 | **JSON API responses are compressed** — zstd / brotli / gzip by `Accept-Encoding`; pages, files and the live socket are left alone. `api/__init__.py` + a `pyproject.toml` dep | **1B** |
| 58 | `7c91ca48` | 08 Dec | 1 +4/−14 | `GET /api/files/preview` sends **private `Cache-Control: max-age=604800, must-revalidate` for images only**; every other preview stays no-cache revalidate | 1B |
| 59 | `a809bc5a` | 08 Dec | 12 +17/−16 | an artifacts-list search matching nothing says **"no artifact matches"**, not "there are no artifacts"; the empty-list line only shows on a truly empty list. FE-only (`ArtifactsDrawer.vue`) + rebuilt bundle | 15 |
| 60 | `aa177032` | 08 Dec | **22 +679/−712** | **thinking traces are read on demand.** A thread read returns **count + duration + tokens per row, no trace text**; new `api/endpoints/thinking.py` (`ThinkingEndpoint("thinking")`, `get(id)`, `id_type = int`) + `api/response/thinking.py` (`ThinkingTraces`); `dto/message.py` and `turn_serializer_service.py` reshaped; `transcript_thinking` table unchanged. FE reads traces on first unfold of the "Thought" head with a placeholder + error line | **1B, 2**, FE |
| 61 | `d700ec8c` | 08 Dec | 1 +1/−1 | `docs/VOCABULARY.md` records the on-demand trace read | — |

## What these 20 changed in the five drift axes
| axis | `ffa7f4fb` (36) | `d700ec8c` (61) | delta |
|---|---|---|---|
| `VERSION` | 1.4.3 | **1.4.3** | none — 25 commits, no release cut |
| `backend/schema.sql` table statements | 39 | **39** | none by name — but `llm_call_log` **columns** moved, see upstream-drift.md §2 |
| `backend/api/routes.py` registrations (`^from .endpoints.` / `^from .actions.` imports, = the `ROUTES` tuple entries, counted 54 both ways) | 52 = 12 Endpoint + 40 Action | **54 = 14 + 40** | **+`Artifacts("artifacts")`, +`ThinkingEndpoint("thinking")`** |
| policy seed triples / distinct perms | 246 / 82 | **261 / 87** | **+15 / +5**: `artifact_modify.{delete,set_private,set_public}`, `artifact_search.{glob,grep}`. And the seed **moved house**: no longer inline in `policy_manager.py`, now the asset **`backend/abilities/assets/policy_defaults.json`** read by `apply_seed()` — v2 keeps it inline (`database/seeders/policy.rs`), which is the shipped form of the "seed inline" decision. v2 seed re-cut to the tip: **261 / 87, set-difference zero** |
| `backend/migrations/` | D 013, M 015 019 runner | **D 013 017 018, M 015 019 runner** | two more ledger steps deleted |
| aggregate base→tip | 391 f, +8,334/−45,664 | **453 f, +10,199/−54,215** | +62 f, +1,865/−8,551 |

## Do-not-port list from this chunk
- rows **47–48** — added and deleted upstream inside 4 commits.
- the `migration_017` / `migration_018` steps — deleted upstream; v2 runs forward from a fresh schema anyway (decision 18, upgrade.md).
- row 42's, 53's and 59's rebuilt `dist/` bundles — build artefacts, not source.
- row 61 — a `docs/VOCABULARY.md` line.
- row 60's `turnSteps.spec.ts` change — a FE unit test, outside the port surface.
- row 57's `pyproject.toml` dep lines — compression comes from Laravel's own response middleware if it has it; check before adding a crate.
