# INDEX — the porting plan, split into chunks
LOAD-WHEN: always, first and by itself. It is the only file to load by default.
SOURCE: replaces `rust/PORTING_PLAN.md` as the thing to load. The monolith (1,454 lines / 228,489 bytes when the split was specified; 1,462 / 229,022 on disk at split time) is left **unmodified**; it is deleted only once `code_agent #217` closes pass 1A, and history keeps it at `d7f8dd6a`.
RULE: **load this index by default; open a chunk only when its LOAD-WHEN line matches the task in hand.** Never load the monolith, and never load more than one chunk per fact — each fact lives in one chunk, other chunks carry a pointer to it.

## FRAMEWORK REFERENCE — always available, never guess an API
- `rust/AGENTS.md` (+ `CLAUDE.md` → `@AGENTS.md`) — the app's own rules: layout, commands, the decisions that change what you write, the skills list. Read before writing framework code. **LOCAL-ONLY — never committed** (root `.gitignore` ignores `AGENTS.md` + `.agents/`, Dylan 5 Dec; committed once at `b0923821`, untracked at `187c1f68`). A fresh clone or another worktree will NOT have them.
- `rust/.agents/skills/` — the 7 official Laravel-for-Rust skills (52 KB). Load the one matching the area. `inertia-frontend` **does not apply** (decision 10 keeps the Vue SPA). Installed 5 Dec from the `laravel new` scaffold; skill text is 0.1-vintage, but it resolves docs at runtime, so the docs it points at are 0.2.0.
- Version-matched docs come from the **pinned crate**, not the web: `sh .agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh` → `~/.cargo/registry/src/index.crates.io-…/laravel-rust-0.2.0/docs` — **69 guides, 1.8 MB**, verified resolving from this app. Start at `<docs>/documentation.md`. Crate root also carries `UPGRADE.md`.
- **`export PATH="$HOME/.cargo/bin:$PATH"` first.** cargo is absent from a non-login shell's PATH, which makes both `make` and `docs-path.sh` fail (`command not found`). Still unfixed in the Makefile → spike-0a.md §15.6.
- The web mirror `~/notes/laravel-rust/raw` (65 files, 64 valid pages) is now **secondary**: the crate corpus has 5 pages it lacks (`documentation.md`, `head.md`, `installation.md`, `search.md`, `upgrade.md`) and is guaranteed to match the `=0.2.0` pin.
- The bundled docs are not infallible: `docs/search.md:92` claims the `database` engine searches SQLite directly — the 0.2.0 code refuses it → corrections.md, framework-fit.md.

## Current state — one screen
| | |
|---|---|
| Branch | **`rc-2.0.0`** (was `rust-v2-port` while `rust/` was plan-only). Commit **and push** after each completed task → state.md, upstream-drift.md §16.3 |
| Base commit | **`cf9fa264`** (v1.4.0, `origin/rc-1.4.0` tip at branching). Upstream is **7 commits past base**, newest `2539f69e`; cumulative diff re-measured 5 Dec **154 files, +8,124 / −2,633** (the earlier "66 files, +2,225 / −1,562" was wrong) → upstream-drift.md |
| Working tree | `/Users/dylangrech/dev/chalie-rust` — a git worktree of `/Users/dylangrech/dev/chalie`. `rust/` is no longer plan-only: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `Makefile`, `build.rs`, `src/`, `database/` are present |
| Plan | **split** — this index + 16 chunks in `rust/plan/`, **1,141 lines / 215 KB** total. Line numbers in each chunk's SOURCE cite the monolith as at 5 Dec; **§ numbers are the stable key**. Pass-1A load set ≈ **69 KB vs 229 KB** for the monolith — the win is per-task load, not total bytes |
| Split audit | Verified 5 Dec by grep, not by section count: every monolith range 16-1462 is claimed by exactly one chunk; 18 constants re-grepped; **one fact was dropped (§12.6 skills — incl. the live `source NOT LIKE 'skill:memory:store:%'` migration predicate) and restored by hand** → corrections.md, memory-search.md |
| Spike 0a | **CLOSED** — `vec0` works through Laravel for Rust and needs no dynamic loading at all; pin `sqlite-vec =0.1.9`; harness deleted, so §15's numbers are citations, not reproducible → spike-0a.md |
| Pass 1A | **in progress** — Laravel migrations under `rust/database/migrations/`; what the first commits must contain → ladder.md §16.5 |
| Pass 1B | not started. Wire contract decision: **go RESTful now** (`resource!`), envelope still reproduced for pass 1 → api.md |
| Engine | option **B — stay on SQLite**, and decision **18 LOCKED = option D**: forward-only migrations in place, one live database file, one rolling pre-DDL safe-keep, no restore tooling → database.md, upgrade.md |
| Decisions | 27 in the ledger. Answered 5 Dec: **19, 17, 20, 26, 4**; **12 and 13 deferred past v2** → decisions.md |
| Live exposure, unaddressed | decision **21** — MCP bound `*:8462` with no auth on this machine → security-mcp.md |
| Drift caveat | everything describing **hand-over and compaction** describes code deleted by `54800b0a` → upstream-drift.md, corrections.md |

## Chunks
| file | what is in it | load when |
|---|---|---|
| state.md | ground rules, baseline and provenance, the port-forward procedure, housekeeping measures, branch/commit rule | starting any task; you need the base commit or a governing rule |
| decisions.md | the whole 27-row ledger: `# / status / decision / consequence / blocked-by`, plus §12.8, §13, §14 and the 5 Dec answers | answering, re-opening or depending on a decision; what blocks a pass |
| ladder.md | the iteration ladder (passes 0-9), the two pass-0 spikes, the two provider-audit corrections, and what pass 1A's first commits must contain | starting or closing a pass; deciding what the next commit under `rust/` is |
| upgrade.md | §12.15 the database-file model, §12.27 the safe-keep measurement, decision 18 option D, and the one ambiguity in decision 26 | touching migrations, install/upgrade, safe-keep, snapshot restore, any `.sqlite` filename |
| database.md | §4 engine decision, §5 the `rust/` skeleton, §6 pass 1A: migration set, builder gaps, type conversions, consequences to accept, acceptance criteria | writing anything under `rust/database/migrations/` or a schema/type question |
| spike-0a.md | spike 0a Q1-Q5 + Q4 trap + §15.6 build gates + §15.7 cross-check: `vec0` loading, virtual tables in migrations, real KNN and FTS, the alter-table rebuild, the pre-DDL safe-keep | writing vector/FTS code or migration signatures; the toolchain and crate pins |
| api.md | §2.2 the HTTP surface today, §7 pass 1B: translations, auth, the RESTful wire contract, envelope, realtime, acceptance | writing or reviewing `rust/src/routes/`, a handler, DTO, middleware, or pass 1B acceptance |
| desktop.md | §12.2 the Tauri 2 app and the sidecar, §12.4 realtime's five corrections, §12.9 the process contract, §12.18 sidecar mechanics and worker counts | touching `desktop/`, the sidecar, `/health` `/ready`, supervision, WS fan-out, bind/TLS defaults |
| frontend.md | §12.3 three Vue workspaces with Flask as asset server, §12.11 keep-the-SPA verdict, §12.20 the six self-corrected figures and gaps 15-17 | touching `public/`/static assets, any client-visible path or envelope change, the WS client, the Inertia question |
| config-identity.md | §12.13 the five configuration layers, §12.14 identity: one account, zero user columns, the desktop/TLS contradiction | designing `rust/src/config/`, the identity migration, sessions/cookies/TLS, the vault, filesystem layout |
| python-surface.md | §2 what exists today, §2.4 the three layers to lose (mypy, the ORM, the threading/queue) with their measured counts, §12.5 agent runtime, §12.10 providers, §12.16 the turn loop, §12.17 the test harness, §12.26 the retry drift | porting or sizing anything that is not schema, routes, desktop shell or search |
| memory-search.md | §12.19 the virtual-table map and the dead companions, §12.23 the sync engine: existence-not-freshness predicate and the freshness hole nothing can heal | writing the initial migration's FTS5/`vec0` statements; pass 8's search design; decisions 20 and 24 |
| security-mcp.md | §12.22 the two unrelated MCP subsystems and the policy table that can never converge, §12.25 the auth-free ingress and the open policy channel | touching MCP, the `policy` table or seed, or any security cross-cut |
| framework-fit.md | §3 the substitution map, §9 framework hazards, §11 where reference material lives, §12 size check, §12.12 the ADOPT/PARTIAL/NONE ledger and the three traps | judging whether Laravel owns a subsystem; sizing any pass beyond schema/routes |
| upstream-drift.md | the drift log, every upstream commit's anatomy, §12.24, the 5 Dec re-measure, and the branch/commit rule | rebasing onto `rc-1.4.0`; re-measuring a count; checking whether a fact describes deleted code |
| corrections.md | every claim the plan retracted, struck (`~~`) or superseded — one line each, with where the truth now lives | before relying on a figure or capability claim, or locking a decision |

## LOAD SETS
- **pass 1A migrations (the job now):** `state.md` + `database.md` + `spike-0a.md` + `ladder.md` + `decisions.md` (#1 #2 #18 #20 #23 #24). Add `upgrade.md` before any DDL or safe-keep code; add `corrections.md` before trusting any FTS5/`vec0`/transaction claim; `memory-search.md` for the virtual-table rows.
- **pass 1B API:** `api.md` + `decisions.md` (#3 #4 #5) + `frontend.md` (every client-visible path/envelope) + `database.md` (pagination and types) + `corrections.md` (the struck SSE rows) + `framework-fit.md` (§3 DTO/auth/pagination rows).
- **desktop-spike:** `desktop.md` + `decisions.md` (#6 #7 #8 #9 #12) + `upgrade.md` (bundle and install) + `config-identity.md` (bind/TLS contradiction) + `spike-0a.md` (packaging a `.dylib`/`.so`) + `frontend.md`.
- **memory-search port:** `memory-search.md` + `spike-0a.md` + `database.md` + `decisions.md` (#1 #6 #20 #24) + `python-surface.md` (§12.16 write path) + `corrections.md` (the withdrawn transaction claims).
- **security remediation:** `security-mcp.md` + `config-identity.md` + `decisions.md` (#21 #22 #23 #25) + `desktop.md` (bind defaults and TLS) + `ladder.md` (which pass carries it) + `upstream-drift.md` (`scratchpad/` gitignore).
- **a new decision being answered:** `decisions.md` alone gives the ledger, the status and what it blocks; then open only the chunks named in that row's blocked-by / consequence column; `upstream-drift.md` if it changes the base; `corrections.md` if it reverses an earlier row.
- **sizing or scoping a pass:** `ladder.md` + `framework-fit.md` + `python-surface.md` (+ `memory-search.md`, `desktop.md`, `frontend.md` as the pass demands).
- **install / upgrade / packaging:** `upgrade.md` + `desktop.md` + `config-identity.md` + `spike-0a.md` + `upstream-drift.md` (packaging is **audit-unsourced** — see framework-fit.md §11).
