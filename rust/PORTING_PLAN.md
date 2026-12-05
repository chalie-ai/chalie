# Chalie v2.0.0 — Python → Rust (Laravel for Rust) porting plan

> **SUPERSEDED — SPLIT.** This monolith (1,454 lines / 228 KB) is being split into
> indexed chunks under `rust/plan/`. **Load `rust/plan/INDEX.md`, then only the chunks
> a given job needs.** This file is retained unmodified only until `code_agent #217`
> closes pass 1A, then it is deleted; history keeps it at commit `d7f8dd6a`.

**Status:** pass 1A in progress on branch `rc-2.0.0`. `rust/` is no longer plan-only —
`code_agent #217` has an untracked skeleton (`Cargo.toml`, `rust-toolchain.toml`,
`Makefile`, `src/`, `database/migrations/`, `database/seeders/`) under review.
The Python backend under `backend/` is untouched.
**Owner:** Chalie, for Dylan.

---

## 0. Ground rules (from Dylan, 2 Dec 2026)

1. **The Laravel way, always.** Where Chalie hand-rolled something in Python because Python had no equivalent, use Laravel's built-in and delete the custom code. This is the single governing rule; when a design question has a Laravel-native answer and a Chalie-native answer, the Laravel-native answer wins unless it breaks the product.
2. **Broken is fine for now.** The first iterations are skeleton only. Chalie will not run from `rust/` until a later pass moves the code out of this folder and wires it in.
3. **Track the baseline.** Everything below is anchored to one commit. Port forward from it as `rc-1.4.0` and `main` move.
4. **Target version is v2.0.0.**
5. **Deletion is the point.** Dylan, 2 Dec 2026: "we drop a lot of custom code and essentially just do a bunch of boilerplate instead." Three named systems are the headline payoff — mypy strict mode and its whole gate apparatus, the custom ORM and hand-rolled SQL, and the hand-rolled threading/queue orchestration. Each is measured and dispositioned in §2.4, and the same instinct applies everywhere: **if we wrote it, assume Laravel has it, and check before porting it.** "Boilerplate instead of custom code" is the target shape, not a downside — the boilerplate is the part that stops needing tests.

### Decisions locked by Dylan (2 Dec 2026)

| Question | Locked answer | Consequence |
|---|---|---|
| Database engine (§4) | **B — stay on SQLite** | No native `full_text` / `db::search` / `vector()`. FTS5 and the six `vec0` companion tables survive as raw SQL inside migrations. `SearchExpanderService` and its `indexed_at` cursors port rather than disappear. The portable single-file database is confirmed as a hard v2 requirement, so the snapshot Time-Machine survives essentially unchanged. |
| Identity (§4) | **Promote `master_account` → `users`** | Laravel auth, `Authenticated<User>`, policies, password reset and `remember_token` become native. No custom guard for the account itself. |
| Wire contract (§7.4) | **Go RESTful now** | `resource!` replaces the CRUD groups, the `-1` create sentinel dies. The Rust route surface is **not** diffable route-for-route against Python, so §2.2 becomes a mapping table, and the chat, Brain and wrapper clients change in the same pass as the port. |

---

## 1. Baseline & provenance

| | |
|---|---|
| Upstream | `https://github.com/chalie-ai/chalie` |
| Default branch | `origin/main` |
| Branch ported from | `origin/rc-1.4.0` |
| **Base commit** | **`cf9fa26443977a3e31ff50f90e2606ea7e7ddf74`** |
| Base date | 2026-12-02 10:30:49 +0100 (Dylan Grech) |
| Base subject | Activity button restored in the top bar while subagents run; chat bundle rebuilt |
| Python version at base | `1.4.1` (`VERSION`, `backend/pyproject.toml`) |
| Working location | `/Users/dylangrech/dev/chalie-rust` |
| Working branch | `rust-v2-port` (tracks `origin/rc-1.4.0`) |
| Checkout kind | git **worktree** of `/Users/dylangrech/dev/chalie` (`gitdir: .git/worktrees/chalie-rust`) |

Note the local `rc-1.4.0` branch in the source repo was **42 commits behind** `origin/rc-1.4.0` at the moment of branching. The base above is the remote tip, so we are correctly anchored. Do not re-anchor to the local branch head (`3b0554a0`, v1.4.0).

**Track `rc-1.4.0`, not `main`.** `origin/main` is a release branch that has fallen **262 commits behind** `origin/rc-1.4.0` and **zero ahead** — its tip is `5046b47f`, *"release: v1.3.1-beta"*, 3 Sep 2026, `VERSION` = `1.3.1-beta`. Every port-forward pull comes from `rc-1.4.0`; merging `main` would be a regression.

### Drift log against the base

| Checked | `origin/rc-1.4.0` tip | Commits since `cf9fa264` | Effect on pass 1 |
|---|---|---|---|
| 2026-12-02 15:38 | `cf9fa264` | 0 | base |
| 2026-12-03 00:15 | `912e29a3` — 23:00, v1.4.1 | **1** | **none** |
| 2026-12-03 06:41 | `912e29a3` | **1** | **none** |
| 2026-12-03 11:50 | `912e29a3` | **1** | **none** |
| 2026-12-03 19:00 | `28fb4838` — 15:28 | 2 | none on 1A/1B. First backend drift — hits pass 7 (§12.24) |
| **2026-12-04 08:00** | **`2b4d7f27`** — 19:02 CET | **3** | **none on 1A/1B. Second backend drift — hits pass 8 / decision 16 (§12.26)** |

**The four-check streak of no drift ended at 19:00.** `origin/rc-1.4.0` moved from `912e29a3` to **`28fb4838`**, so we are now **two commits** behind base. Cumulative: **29 files, 1,048 insertions, 642 deletions.** The first commit is still frontend-only; the second is the **first backend commit since we branched**, and it lands inside §12.16's pass-7 scope rather than pass 1. No schema change, no migration, no controller moved — **pass 1A and 1B are still unaffected and no rebase is forced.**

Two provenance facts recorded by the ops audit, because they will otherwise be rediscovered the hard way:

- **The local `rc-1.4.0` working copy in `/Users/dylangrech/dev/chalie` is still at `3b0554a0` (v1.4.0) and is dirty** — `M backend/services/memory_step_service.py`, `M backend/services/prompt_service.py`, `?? backend/services/llm_clients/strata.py` (38 lines, raises `ImportError` on import, decision 15), plus an empty `c1.txt` and a `scratchpad/`. **580 files differ between that tree and our base** (+21,100 / −30,395), `backend/tests` alone by 113. Any measurement taken from that directory is not a measurement of the baseline. All audit numbers in this plan are taken at `cf9fa264` — either from the worktree or from `git archive`.
- **Test volume grew after the base.** On-disk tree: 228 test files / 957 defs / 54,081 test LOC. At `cf9fa264`: 211 / 821 / 42,013. The suite added ~10k lines between the two. Re-measure it on every rebase, alongside the schema and route inventories.

**Commit 1, `912e29a3` — the read-aloud player rework.** 26 files, every one under `frontend/apps/interface/`: four Vue components, one composable, one util, two specs, and a rebuilt `dist/`. Zero backend files, zero migrations, zero controllers, zero schema change, and `cf9fa264` is a clean ancestor of it. Worth recording because the drift was entirely frontend for four checks running — the Vue packages are still moving underneath §12.3, and their built `dist/` is committed to the repo and re-hashed on every release build. That is the tree Flask serves with `immutable` one-year caching, so the Rust asset server takes over a **committed, content-hashed** `dist/`, not a build step.

**Commit 2, `28fb4838` — the first backend drift, and it is aimed at pass 7.** Three files, 230 insertions / 68 deletions: `backend/services/turn_handover_service.py` (+106), `backend/services/transcript_service.py` (9), `backend/tests/test_turn_handover.py` (+183). Substance, from the message: a mid-turn hand-over is now built **only from what the turn's last request already carried** — that thread's history above the compaction point, this exchange's replies and tool results, its input, and the hand-over it carries — so it "can therefore never be larger than a request the provider just accepted". Previously it read every row and tool result of the whole turn, including already-compacted work, and "reached nearly double the context window". Detail in §12.24.

**Commit 3, `2b4d7f27` — the provider retry policy, aimed at pass 8.** Two files, 76 insertions / 16 deletions: `backend/controllers/message_processor.py` (+78) and `backend/tests/conftest.py` (+14). A failed provider send is now retried **10 times**, waiting 1 s and then doubling each time up to **512 s — about 17 minutes in all**. Before: 3 back-to-back attempts that all failed "within a fraction of a second whenever the model server was restarting or briefly down", and turns — subagents above all — crashed. A Stop or cancel during a wait now ends the turn within a second instead of after the wait. Cumulative drift past base is now **3 commits, 31 files, 1,124 insertions, 658 deletions**. Still no schema, no migration, no HTTP route — **pass 1A and 1B remain unaffected and no rebase is forced.** Detail in §12.26.

### Port-forward procedure

```sh
cd /Users/dylangrech/dev/chalie-rust
git fetch origin
git log --oneline cf9fa264..origin/rc-1.4.0        # what landed since our base
git rebase origin/rc-1.4.0                          # or merge, once rust/ has commits worth preserving
git rev-parse HEAD                                  # record the new base here
```

Update the **Base commit** row every time we rebase. Python-side changes are re-read against this table: the schema inventory (§2.1) and the route table (§2.2) are the two things that drift.

---

## 2. What exists today

Whole backend: **766 Python files, 70,348 lines** excluding `tests/`.

### 2.1 Database today — the thing we are dropping

Shape lives in `backend/schema.sql` (826 lines), applied by `services/versioned_database_service.py`:

- Every release opens a **new SQLite file** `data/chalie-<version>.sqlite`, builds it from `schema.sql`, then copies the previous release's tables forward one autocommit `INSERT-SELECT` at a time. An existing file is never altered in place — no `ALTER`, no `DROP`.
- A table SQLite cannot read costs only itself: the failure is logged, recorded in `database_lineage.failed_tables`, and the copy continues.
- One-time **data** migrations run separately via `migrations/runner.py` against a `schema_migrations` ledger inside the database, each step self-checking with `needed(conn)` before `apply(db_path)`.
- 24 shipped data-migration modules (`migration_002_…` through `migration_026_threads_archived.py`).

**37 real tables + 9 virtual tables.**

| Group | Tables |
|---|---|
| Conversation | `threads`, `transcript`, `transcript_files`, `transcript_thinking`, `voice_transcript`, `tool_calls`, `compactions`, `turn_executions`, `message_queue`, `agents`, `plan_tasks` |
| Memory | `episodes`, `data_graph`, `data_graph_edges`, `memory_graph`, `memory_map`, `user_synthesis` |
| Identity & auth | `master_account`, `auth_sessions`, `vault_config`, `vault_secrets`, `wrapper_tokens`, `projects` |
| Configuration | `settings`, `providers`, `tool_configs`, `mcp_client_servers`, `policy`, `policy_blocked_log` |
| Product features | `scheduled_items`, `lists`, `list_items`, `emails_sent` |
| Telemetry | `llm_call_log`, `policy_blocked_log` |
| Schema bookkeeping | `schema_version`, `database_lineage`, `schema_migrations` |
| FTS5 virtual | `episodes_fts`, `data_graph_fts`, `memory_graph_fts` |
| sqlite-vec virtual | `episodes_vec`, `scheduled_items_vec`, `lists_vec`, `data_graph_key_vec`, `data_graph_value_vec`, `memory_map_cues_vec` |

Conventions the current schema encodes (and that a migration must undo or convert): JSONB→`TEXT`, `TEXT[]`→`TEXT` (JSON array), `TIMESTAMPTZ`→`TEXT` ISO-8601, UUIDs generated application-side into `TEXT`, vectors in **companion `vec0` tables joined by rowid**, booleans as `INTEGER`, soft deletes as `deleted_at`/`removed_at`/`tombstoned_at` `TEXT`.

### 2.2 HTTP API today

A hand-rolled contract on Flask + Flask-RESTX. It is well-shaped and it maps onto Laravel routing cleanly — this is the part that genuinely ports without a rewrite.

- `api/endpoint.py` — `Endpoint` base owns *all* route generation, auth and error envelopes. Generated per mounted group:
  - `GET /api/{slug}/all` → `get_all(page, limit)`
  - `GET /api/{slug}/<id>` → `get(id)`
  - `POST /api/{slug}/<id>` → `post(id, data)`, with id `-1` meaning *create*
  - `DELETE /api/{slug}/<id>` → `delete(id)`
- `api/action.py` — `Action(slug, verb)` base for verb-shaped routes: `/api/{slug}/{verb}` and `/api/{slug}/{verb}/<id>`. Kebab-case verbs only. Nested resources are actions (`GET /api/lists/items/<list_id>`).
- `api/routes.py` — the single mount table, plus an import-time check that refuses to boot if a declared controller is missing from it. **12 `Endpoint` groups + 43 `Action` groups = 55 mounted controllers.** Measured handler counts: 82 methods named `get_all`/`get`/`post`/`delete`; 49 further verb methods under `api/actions`.
- Slugs mounted: `agents`, `asks`, `browser`, `capabilities`, `files`, `lists`, `mcp-clients`, `mcp-server`, `memory`, `policies`, `projects`, `providers`, `scheduler`, `settings`, `snapshot`, `threads`, `tool-calls`, `voice`, `wrappers`.
- Outside the ROUTES table: `api/user_auth.py` (`/api/auth/status|register|login|logout`), `api/system.py` (9 routes: `/api/system/status`, six `/api/system/observability/*`, `/api/system/settings/<key>`, `/api/system/network`) and the health namespace (`/health`, `/ready`, `/metrics`), plus static/SPA serving for `/`, `/login`, `/on-boarding`, `/brain`.
- Auth: `api/auth.py::require_auth` — signed `chalie_session` cookie first, `Bearer <token>` via `wrapper_tokens` second; both refuse while the vault is sealed. `cookie_only_methods` marks handlers a bearer wrapper may never call.
- Errors: `EndpointError`/`NotFoundError`/`ForbiddenError` mapped onto one uniform JSON error envelope by the base class. Handlers never build error bodies.
- DTO layer: `api/dto/`, `api/request/` (19 modules), `api/response/` (28 modules) — pydantic, one typed contract per direction, plus a swagger bridge.
- Realtime: `flask-sock`, two sockets — `/ws` (turn/tool frames, asks, live state) and `/ws/browser/<tab_id>` (interactive browser hand-off: key, mouse, wheel, size input events).

### 2.3 Third-party and custom Python we should stop owning

62 direct PyPI dependencies. Most exist because Python's standard library has nothing. The map in §3 is the working list.

### 2.4 The three layers we are most glad to lose — measured

Dylan, 2 Dec 2026: the port's payoff is **typing discipline, the ORM, and concurrency**, all three of which we currently own ourselves. Measured against the base commit so the deletion is auditable rather than felt.

**(a) mypy strict mode — the whole apparatus goes.**

| | |
|---|---|
| `mypy==2.4.0`, pinned exactly in `backend/pyproject.toml` | because "a range lets a fresh install fail the gate on unchanged code" |
| `[tool.mypy] strict = true`, plus `strict_bytes = true` | documented as "Global strict mode, no exceptions… There is deliberately no relax/override block" |
| `tests/test_static_typing_gate.py` | a test whose only job is to enforce the bar, and to **ban `# type: ignore` and explicit `Any`** |
| `tests/test_ability_returns_tool_result.py` | a test enforcing the `ToolResult` return type across the abilities package |
| `backend/stubs/flask_restx/__init__.pyi` | 27 hand-written stub lines, existing only because flask_restx ships no `py.typed` |
| 5,306 `def` lines, **4,693 with a return annotation** | 88% of every function signature in the backend |
| 2,916 lowercase generics, 1,081 `\| None`, 150 `Optional[` | the annotation surface |
| **1,374 `cast()` and 633 `isinstance()`** | ~2,000 sites where we assert a type the compiler could not see |
| **0 `type: ignore`, 2 `Any`** | the gates work. The discipline is already total |
| 445 files import `typing` | |

Rust does not *improve* on this — it makes it **unwriteable**. The gate tests, the stubs folder, the mypy pin, 4,693 return annotations and roughly 2,000 cast/isinstance assertions all become noise the compiler handles. This is the cleanest deletion in the whole port: nothing about the product changes, and a few thousand lines of ceremony disappear.

**(b) The custom ORM and hand-rolled SQL.**

| | |
|---|---|
| `models/model.py` | 221 lines — the active-record base class |
| `models/query.py` | 266 lines — the query builder |
| `models/serializable.py` | 43 lines |
| `services/database.py` | the gateway: connection, sqlite-vec load, locks |
| ~40 model modules under `models/` | transliterate to `#[model]` structs |
| **500 raw SQL statements**, **669 `execute`/`executemany` calls**, **1,018 references to `sqlite3`**, across **121 files** | outside `migrations/` and `schema.sql` |

Roughly **530 lines of ORM core** plus **500 hand-written statements**. Eloquent plus `query!` replaces the lot — and critically, relationships become *typed*: `HasMany<Post>`, `BelongsToMany<Role, Membership>`, `HasOne<Option<Profile>>`, with an unloaded relation panicking rather than silently issuing a query, so N+1 is structurally impossible.

Honest limit, already noted in §6.5 and worth repeating here: **`db::query!` does not validate SQL text against the live schema at compile time.** Only model column descriptors and the `create!`/`update!`/`row!`/`joined!` macros are compile-checked. The win comes from *migrating away from* raw SQL, not from wrapping it. Some of the 500 — the FTS5 `MATCH`, the `vec0` KNN, the `INSERT-SELECT` copy machinery — will not be expressible in the builder and stay raw. Budget for roughly a third staying raw.

**(c) Threads, locks and the hand-rolled queue.**

| Own infrastructure that Laravel supplies | LOC |
|---|---|
| `cron/base.py` + four job modules — our poller and firing loop | 591 |
| `services/turn_execution_service.py` — turn orchestration | 412 |
| `services/write_queue_service.py` — serialised write lane | 264 |
| `consumer.py` — thread-per-worker with a `_thread_excepthook` | 125 |
| `services/message_queue_service.py` + `models/message_queue.py` | 179 |
| `workers/` — mcp-client, tmp-cleanup, rest-api loops | 140 |
| **total** | **≈1,711 lines** |

| Raw concurrency primitives in use | count |
|---|---|
| files importing `threading` | 84 |
| `Lock()` / `RLock()` / `Semaphore()` instantiations | 52 |
| `.start()` / `.join()` pairs | 77 |
| `ThreadPoolExecutor` | 10 files |
| `Event()` / atomic flags | ~75 |
| `queue.Queue` | 7 |
| `atexit` handlers | 4 |

Laravel's answer is **queues for retryable dispatched work** (`#[job]`, `queue::batch`, `queue::chain`, retries, backoff, `failed_jobs`, `queue::fake()` in tests), **the scheduler for time** (`#[schedule::tasks]`, replacing `cron/base.py` outright), **tasks for in-process concurrency** (`task::try_join!`, `task::map`, `task::timeout` — all carrying application context and tracing spans, which `tokio::spawn` does not), and **workflows for long-running durable state** (`run.step`, `run.sleep`, `run.wait_for`). The `_thread_excepthook` and every `try/except` guarding a worker thread die with this: a failed job is recorded in `failed_jobs` and re-runnable by command.

Honest limits, both from the framework's own docs:

- **Not all 52 locks die.** Rust's `Send`/`Sync` erase the *bug class* — a data race becomes a compile error — but genuinely shared mutable state still needs a `Mutex`/`RwLock`/`watch`. What disappears is the discipline of *remembering* to lock, and the 77 manual start/join lifecycles.
- **Long-lived I/O loops are not queue jobs.** The browser CDP reader thread, the Home Assistant websocket handler and the Telegram long-poll loop are persistent connections, not retryable units of work. Those become Tokio tasks, and where they need a beat, **ticks** (`ticks.every(…)` inside the server and worker processes). Laravel says this explicitly: `task::background` is *not* a queue substitute — no retries, lost on an unclean exit.
- **`message_queue`'s lane serialisation is domain, not plumbing** — already flagged as deliberately-not-Laravel's in §3. Laravel queues give priorities, delays and batches, not per-conversation ordering guarantees. The lane logic survives as a job middleware or a claimed lock; it does not come free.

---

## 3. Laravel-native substitution map

| Today (Python / custom) | Laravel for Rust built-in | Verdict |
|---|---|---|
| Flask + Flask-RESTX + uvicorn | Axum/Tokio substrate, `src/routes/*.rs`, `route!`/`resource!` | Replace |
| `Endpoint`/`Action` route-generating classes | Route files + handler fn identity; routes are keyed by handler, so renames are compiler-propagated | Replace |
| pydantic request DTOs | `Valid<T>`, `#[derive(Validate)]`, `request.validate::<T>()`; `#[laravel::input(fills = Model)]` merges DTO with the mass-assignment whitelist; `Sometimes<T>` types a partial update | Replace |
| pydantic response DTOs | `Serialize` on the returned struct; models serialise directly | Replace |
| `require_auth` decorator | Route middleware group + `Auth<User>` / `Authenticated<User>` extractors | Replace |
| `cookie_only_methods` guard | Middleware attached to specific routes, or `without_middleware` | Replace |
| Uniform JSON error envelope | `#[derive(Status)] #[status(409)]` typed errors, `errors.status::<T>(code)`, per-type `.render(..)` | Replace with a render shim |
| `auth_sessions` table + `MemoryStore` fallback | `laravel::session::table!()` + database session driver | Replace |
| `werkzeug.security.generate_password_hash` | Laravel hashing (`Hash::check`, argon2id/bcrypt) | Replace |
| `cryptography` for column encryption | `encrypt()`/`decrypt()`, typed `Encrypted<T>` model column | Partial — see §6.4 |
| `LOGIN_RATE_LIMIT` hand-counted counter | `rate_limit::attempt("login", Limit::…)` middleware, also usable as job middleware | Replace |
| Flask-CORS + `deployment_domain` lookup | `src/config/cors.rs`, `HandleCors` in the global stack | Replace |
| `after_request` security headers | `SecurityHeaders` global middleware (ships `X-Frame-Options: SAMEORIGIN`, `X-Content-Type-Options: nosniff`) | Replace |
| Trusted-proxy handling | `TrustProxies` + `TrustHosts` globals (on in production) | Replace |
| `backend/schema.sql` + `VersionedDatabaseService` | `database/migrations/*.rs` compiled into the binary, `laravel migrate` | **Replace — pass 1** |
| `migrations/runner.py` + `schema_migrations` ledger | Laravel's own `migrations` table, tracked by filename | **Replace — pass 1** |
| Hand-written page/limit pagination + `max_limit = 100` | `paginate` / `simple_paginate` / `cursor_paginate`, `with_query_string()` | Replace |
| `models/model.py` + `models/query.py` + `models/serializable.py` + 500 hand-written SQL statements | Eloquent: `#[model]`, typed `HasMany`/`BelongsTo`/`BelongsToMany`, `query!`, `create!`/`update!`/`row!`, ambient `db::transaction` | **Replace — headline win**, §2.4(b). Caveat: `query!` does not compile-check SQL text; expect ~a third of the 500 to stay raw |
| mypy 2.4.0 `--strict` + `strict_bytes`, `test_static_typing_gate.py`, `test_ability_returns_tool_result.py`, `stubs/flask_restx/*.pyi`, 4,693 return annotations, 1,374 `cast()`, 633 `isinstance()` | Rust's type system; `Valid<T>`/`#[derive(Validate)]` for wire input; enums for discriminated unions | **Delete outright — the cleanest deletion in the port**, §2.4(a) |
| Background worker threads, `consumer.py`, `workers/`, `_thread_excepthook` | `laravel queue:work`, `#[job]` with `tries`/`backoff`/`timeout`/`failed`, `queue::batch`, `queue::chain`, `queue::fake()`, `failed_jobs` table, `queue:retry` | **Replace — headline win**, §2.4(c) |
| `threading.Thread` in 84 files, 52 locks, 77 start/join pairs, 10 `ThreadPoolExecutor` | Tokio through `task::try_join!` / `task::map` / `task::timeout` / `task::spawn_blocking` — all context- and span-preserving, unlike `tokio::spawn`; ticks for in-process beats; `Send`/`Sync` kills the race class | Replace — **but persistent I/O loops become tasks/ticks, not jobs** |
| `services/message_queue_service.py` + `models/message_queue.py` (the dispatch half only) | `queue::bulk`, `dispatch()`, `.delay(..)`, `attempt.release(delay)` | Replace the dispatch half. **Lane serialisation stays ours** — Laravel gives priority and delay, not per-conversation ordering |
| `turn_execution_service.py` (412 lines of orchestration) | `laravel::workflow` — `run.step`, `run.sleep`, `run.wait_for`, durable replay, `workflow:recover` | Strong candidate, unverified whether a turn fits deterministic replay. Investigate before pass 5 |
| `cron/` poller + `scheduled_items` firing loop | `#[schedule::tasks]` + `schedule:run` cron line — **see the caveat in §6.5** | Partial |
| `services/websocket` broker + `flask-sock` | Broadcasting + Reverb (`#[event(broadcast(...))]`, channel auth in `src/routes/channels.rs`, Inertia live props) | Replace for fan-out; **not** for `/ws/browser` (§7.6) |
| `sqlite-vec` + six `vec0` companion tables | **No native substitute on SQLite.** `table.vector()` needs pgvector or MariaDB 11.7+. We write the `vec0` DDL and the KNN queries as raw SQL ourselves | **Keep** — §4, option B |
| FTS5 virtual tables + `SearchExpanderService` `indexed_at` cursors | **No native substitute on SQLite.** `full_text()` and `db::search()` are Postgres/MySQL/MariaDB only. Raw `MATCH` SQL, our own | **Keep** — §4, option B. **This is the one place rule 1 cannot apply**, and it is worth naming: rule 1 says use the Laravel way, and for search on SQLite there is no Laravel way |
| In-house caches / `MemoryStore` | `laravel::cache`, `cache::tables!()`, Redis store; cache store choice is load-bearing for locks, debounce and `queue:restart` | Replace |
| `requests` / `httpx` for outbound HTTP | Laravel HTTP client | Replace for our own calls |
| Feature switches / debug flags | `laravel::feature::table!()` feature flags | Replace (later) |
| `logging` + correlation ids | `laravel::log`, structured logging, `tracing` spans carried across queue/workflow/task boundaries | Replace |
| `console` argparse wrappers | `#[command("name:here")]` async fns, clap-derived CLI from parameter types, doc comments become `--help`, typed exit codes | Replace |
| Sentry-ish error reporting | `laravel::report(e)`, 5xx-vs-4xx distinction, error events | Replace |
| `PyYAML`/`vobject`/`icalendar`/`caldav`/`imapclient`/`feedparser`/`trafilatura`/`pdfplumber`/`python-docx`/`python-pptx`/`rapidocr`/`kokoro-onnx`/`moonshine`/`onnxruntime`/`tokenizers`/`huggingface-hub`/`numpy` | **No equivalent.** Stays as Rust crates or as the same binaries driven through `laravel::process` | Keep |
| `anthropic` / `openai` / `google-genai` SDKs | No first-class crate. Build on Laravel's HTTP client, or pick community crates | Keep as our own layer |

**Deliberately not Laravel's:** the vault's sealed/unlocked lifecycle, `message_queue`'s lane serialisation, the ability registry, tool policy, memory decay. Those are domain, not plumbing.

---

## 4. The database engine — **RESOLVED: option B, stay on SQLite**

**Decided by Dylan, 2 Dec 2026.** Chosen over the recommendation. The A/B/C analysis below is kept as the reasoning trail.

**What B buys:** the single-file, zero-daemon install survives exactly as shipped. `VersionedDatabaseService` portability, the snapshot zip and the "a corrupt table costs only itself" safety net all keep working, so pass 9 (snapshot export/restore) becomes a near-straight port instead of a re-design around `pg_dump`.

**What B costs:** rule 1 cannot apply here. There is no Laravel-native full-text or vector path on SQLite, so we keep writing our own. Every FTS5 and `vec0` statement lives as raw SQL in a migration, `db::query!` never type-checks that SQL, and `SearchExpanderService` plus the `indexed_at` bookkeeping columns survive into v2 rather than being retired.

**What B simplifies:** no `match tx.driver()` branching for search at all — SQLite is the only branch. §6.3 gets shorter, not longer.

**Revisit trigger:** if the raw-SQL FTS5/`vec0` surface proves unmaintainable in Rust, A and C stay on the table. Cheap to reverse before pass 9, expensive after.

**Fact from the docs:** Laravel for Rust's schema builder supports PostgreSQL, MySQL, MariaDB and SQLite. But `full_text()` / `db::search()` work on **PostgreSQL, MySQL, MariaDB only**, and `vector()` / `ensure_vector_extension()` work on **PostgreSQL (pgvector) and MariaDB 11.7+ only**. Neither is available on SQLite.

Chalie today is SQLite + FTS5 + sqlite-vec, and the whole product premise is a portable single-file database you can carry in a snapshot zip.

| Option | Gain | Cost |
|---|---|---|
| **A. PostgreSQL + pgvector** | `db::search` and `vector()` become native. FTS5 tables, the six `vec0` companion tables, `SearchExpanderService` and its `indexed_at` cursors all disappear. Ranking, `.websearch()`, `.language()`, HNSW cosine indexes for free | Loses the single-file, zero-daemon install. Snapshot Time-Machine, `VersionedDatabaseService` portability and the "corrupt table costs only itself" safety net all need rethinking. Requires `pgvector` and, for `schema:dump`, `pg_dump`/`psql` on the host |
| **B. Stay on SQLite** | Keeps the local-first install story exactly as shipped. Laravel supports SQLite fine (`?mode=rwc` creates the file) | We hand-write every FTS5 and `vec0` statement as raw SQL inside migrations and keep the whole search-expansion layer ourselves. `db::search` and `vector()` are simply not available |
| **C. SQLite for dev/tests, Postgres in production** | Native search + vector in production, cheap local dev; the schema builder generates engine-specific DDL from one definition | Two engines to keep honest. The FTS/vector migration files must branch on `tx.driver()` (§6.3), and `full_text`/`vector` are unavailable in the SQLite test path, so those features cannot be integration-tested locally without a Postgres test database |

**Draft recommendation was C. Not taken.** The argument for C was rule 1 — native full-text and native vector columns retire roughly a whole service layer and six virtual tables. Dylan chose B, so that argument is overruled on the grounds that the single-file, local-first database is not negotiable. Recorded here so the reasoning is not re-litigated in pass 8.

**Identity — RESOLVED: promote `master_account` to `users`.** Laravel's authentication, `Authenticated<User>`, policies, password reset and `remember_token` all expect a `users` model. `master_account` is a one-row table with `password_hash`, so the promotion is a rename plus two added columns, and it makes the whole auth surface native instead of a custom guard for as long as Chalie exists. Migration `2026_12_02_000100_create_identity_tables.rs` creates `users` directly — there is no separate rename step, because nothing has shipped yet.

---

## 5. Project skeleton that will grow under `rust/`

Nothing here is created yet — this is the layout the plan assumes. Crate name is fixed by the framework: the library is always `app`.

```
rust/
  PORTING_PLAN.md              ← this file
  Cargo.toml                   features: database-sqlite, redis, reverb
                               NOT database-postgres (option B, §4); NOT inertia until §10.5 is decided
  build.rs                     cargo::rerun-if-changed = database/migrations, database/schema
  database/
    migrations/                ← every .rs file, flat, no subdirectories
    schema/                    ← schema:dump output, committed
  src/
    app.rs                     configure(): middleware, migrations!, schema!, ticks
    lib.rs                     every mod line — a missing mod silently skips the file and its attributes
    routes/                    api.rs (the 55 controllers), auth.rs, channels.rs, console
    http/handlers/             one module per controller group
    http/middleware/           VaultSealed, CookieOnly, BearerWrapper
    models/                    one model per table
    validate/                  request DTOs (Valid<T>)
    dto/                       response structs
    jobs/                      queueable jobs
    console/                   #[command] fns + #[schedule::tasks]
    config/                    database.rs, cors.rs, services.rs, queue.rs, reverb.rs
  tests/                       #[laravel::test] — HTTP tests over views/routes are mandatory
```

Framework table macros to consume rather than hand-write: `laravel::session::table!()`, `laravel::cache::tables!()`, `laravel::queue::tables!()`, `laravel::feature::table!()`, and `laravel::workflow::tables!()` if durable multi-step jobs get used.

---

## 6. Pass 1A — the database migration

Goal: **delete the schema builder entirely.** `backend/schema.sql`, `services/versioned_database_service.py`, `migrations/runner.py`, `migrations/migration_*.py`, the `schema_migrations`/`schema_version`/`database_lineage` tables — all gone, replaced by an initial set of Laravel migration files that create today's schema.

### 6.1 Why this is a clean swap

Both systems do the same job. Chalie's runner already records one row per applied step in a ledger and skips applied steps; Laravel does the same in its `migrations` table, keyed by filename. Chalie's `needed(conn)` precondition is Laravel's `migrate:fresh`-and-start-over model instead. We gain: migrations compiled into the binary (no SQL file shipped to the server), one transaction per migration with clean rollback on Postgres and SQLite, and typed query APIs available *inside* the migration.

### 6.2 Proposed initial set

Ordered, one file per concern rather than one giant file — the docs warn MySQL/MariaDB implicitly commit DDL, and separate files keep a partial failure cheap to reason about. Flat directory; `migrations!` does **not** scan subdirectories.

| File | Contents |
|---|---|
| `0001_01_01_000000_create_sessions_table.rs` | `laravel::session::table!()` — replaces `auth_sessions` |
| `0001_01_01_000001_create_cache_table.rs` | `laravel::cache::tables!()` — `cache`, `cache_locks` |
| `0001_01_01_000002_create_jobs_table.rs` | `laravel::queue::tables!()` — `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs` |
| `2026_12_02_000100_create_identity_tables.rs` | `users` (from `master_account`, with `password` + `remember_token`), `vault_config`, `vault_secrets`, `wrapper_tokens`, `projects` |
| `2026_12_02_000200_create_configuration_tables.rs` | `settings`, `providers`, `tool_configs`, `mcp_client_servers`, `policy`, `policy_blocked_log` |
| `2026_12_02_000300_create_conversation_tables.rs` | `threads`, `transcript`, `transcript_files`, `transcript_thinking`, `voice_transcript`, `tool_calls`, `compactions`, `turn_executions`, `message_queue`, `agents`, `plan_tasks` |
| `2026_12_02_000400_create_memory_tables.rs` | `episodes`, `data_graph`, `data_graph_edges`, `memory_graph`, `memory_map`, `user_synthesis` |
| `2026_12_02_000500_create_product_tables.rs` | `scheduled_items`, `lists`, `list_items`, `emails_sent`, `llm_call_log` |
| `2026_12_02_000600_create_search_tables.rs` | the three FTS5 virtual tables and the six `vec0` companion tables, as raw SQL. ~~**Must run outside the migration transaction**~~ — **withdrawn by §15.2**: FTS5 and `vec0` virtual tables were created inside a migration transaction without error, so this file may take `&mut AnyTransaction`. The non-transactional `&AnyConnection` shape stays available, chosen per migration by function signature, not by config. |
| `2026_12_02_000700_seed_settings.rs` | the four `INSERT OR IGNORE` settings rows — as a `#[seeder]`, not a migration |

**Dropped outright:** `auth_sessions`, `schema_version`, `database_lineage`, `schema_migrations`.

**Kept, contrary to the first draft of this plan:** the three FTS5 tables and the six `vec0` companion tables survive, because option B has no native substitute for them. They are no longer oddities to abolish — they are part of the schema Laravel must create, and they are the single biggest reason the initial migration cannot be pure schema-builder DSL.

### 6.3 Schema-builder gaps that force raw SQL

These are real, measured against the current DDL. Under option B there is exactly one engine, so **no `match tx.driver()` branching is needed anywhere** — each gap below is a single SQLite statement issued with `tx.query(raw)`, the pattern the docs demonstrate.

1. **Virtual tables — the new biggest gap.** The three FTS5 tables and six `vec0` companions are not expressible in the builder at all. ~~and SQLite will not create them inside a transaction~~ — **withdrawn by §15.2**: on laravel-rust 0.2.0 both FTS5 and `vec0` virtual tables are created inside the migration transaction cleanly. Preserve the `content=` external-content FTS setup and the `rowid` join discipline: the `vec0` companions key on the source rowid, so every integer-PK table they hang off must keep `INTEGER PRIMARY KEY` and must never be migrated to a uuid key.
2. **Partial indexes.** The schema builder has no `WHERE` on an index. Chalie has **at least seven**: `idx_episodes_channel`/`_composite`/`_apex`/`_consolidated_into` (`WHERE deleted_at IS NULL` variants), `idx_lists_active`, `idx_list_items_active`, `idx_wrapper_tokens_hash` (`WHERE revoked_at IS NULL`), `idx_turn_executions_open` (`WHERE ended_at IS NULL`), `idx_data_graph_active`/`_live`. SQLite supports them natively; write them as raw SQL.
3. **Case-insensitive unique names.** `projects.name UNIQUE COLLATE NOCASE` and `idx_lists_name_unique ON lists(name COLLATE NOCASE) WHERE deleted_at IS NULL`. Carry them over verbatim — `COLLATE NOCASE` is SQLite-native, so option B makes this gap disappear rather than harder.
4. **`CHECK (… IN (…))` state machines.** `tool_calls.state`, `plan_tasks.status`, `agents.status`, `turn_executions.state`, `policy.setting`, `episodes.salience BETWEEN 1 AND 10`. Keep `string` plus a raw `CHECK` and enforce the real constraint in Rust with an enum. (The builder's `enumeration()` is moot here — on SQLite it would just be a plain TEXT column anyway.)
5. **Composite primary keys.** `transcript_files (transcript_id, path)`, `voice_transcript (transcript_id)`. Use `table.primary([...])`.
6. **Generated/derived columns, `datetime('now')` defaults and the `updated_at` trigger.** `.default(db::raw!("datetime('now')"))` covers the defaults. `updated_at` refresh stays a raw `CREATE TRIGGER … AFTER UPDATE … BEGIN … END` — `.use_current_on_update()` is MySQL/MariaDB only, so the trigger is one more raw-SQL object living outside the builder.
7. **Unique partial index on `message_queue (channel, role, thread_id)`** — plain unique, fine in the builder.
8. **`indexed_at` bookkeeping columns survive.** Under option B they still drive the FTS/`vec0` expander, so they stay in the schema and `SearchExpanderService` ports across with them. This is the layer that option A/C would have deleted.

### 6.4 Type conversions in the initial migration

| Chalie today | Laravel column | Rust field |
|---|---|---|
| `INTEGER PRIMARY KEY AUTOINCREMENT` | `table.id()` | `i64` |
| `TEXT` uuid primary keys (`episodes`, `lists`, `tool_configs`, `mcp_client_servers`, `wrapper_tokens`) | `table.uuid()` / `foreign_uuid()` | `laravel::str::Uuid` |
| `TEXT` ISO-8601 timestamps | `table.timestamp()` (UTC) / `timestamps()` | `laravel::time::Timestamp`, `Option<T>` when nullable |
| `TEXT` holding JSON | `table.json()` | `serde_json::Value` or `db::Json<T>` |
| `INTEGER` 0/1 booleans | `table.boolean()` | `bool` |
| `BLOB` (vault nonces, wrapped keys, `providers.api_key`) | `table.binary()` | `Vec<u8>` |
| `REAL` lat/lon/weights | `table.double()` | `f64` |
| `deleted_at` / `removed_at` / `tombstoned_at` | `table.soft_deletes()` where it is a real soft delete | `Option<Timestamp>` |
| companion `vec0` table joined by rowid | **stays a `vec0` virtual table**, created by raw SQL in `000600`. Source table keeps `INTEGER PRIMARY KEY` so the rowid join holds | `Vec<f32>` on the model; the companion holds the blob |
| FTS5 `content=` shadow table | **stays an FTS5 virtual table**, created by raw SQL in `000600` | queried with raw `MATCH` SQL. There is no `db::search` on SQLite |

The vault stays envelope encryption with a passphrase-derived KEK — Laravel's `Encrypted<T>` is app-key-based and has no notion of a sealed state, so do **not** blindly convert `vault_secrets` to it. `providers.api_key` and `settings.encrypted_value` are good candidates once the vault is a container-bound service.

### 6.5 Consequences to accept, not paper over

- **Forward-only.** No `down()`, no rollback command. Undo is a new forward migration.
- **Never edit or rename a released migration** — they are tracked by filename. An edited one never re-runs; a renamed one runs twice. During pre-release development, edit freely and `migrate:fresh`.
- **The schema becomes a build artifact.** `migrations!` embeds the `.rs` files at compile time; `build.rs` must watch the directory or new files are silently invisible.
- **The per-release database file is a live decision, not a settled deletion.** *(Corrected 3 Dec after reading `versioned_database_service.py` in full — see §12.15, decision 18.)* The first draft of this bullet asserted the model "goes away" and that rollback becomes a copy-aside-then-migrate dance. That understates what would be deleted: 728 lines with per-table autocommit isolation, an explicitly reverted in-place converge from 1.3.0, `vec0`-copies / FTS5-rebuilds / shadow-table exclusion, `sqlite_sequence` carry, and a **3-file retention window that is two releases of working downgrade**. It also misses that Chalie performs **no DDL at upgrade at all**, which makes the Laravel migration model and the current model far more compatible than assumed — §12.15 shape **B** (migrations own the shape, a slimmed service carries rows between per-release files) keeps rule one *and* the rollback story. What staying on SQLite definitely saves either way is the export path — a snapshot is still a `pyzipper`-equivalent zip of one `.sqlite` file, so pass 9 stays a port, not a re-design around `pg_dump`.
- **`migrate` takes no distributed lock.** Not a problem for a single-machine product, but a deployment step must run it once.
- **`migrate:fresh` drops everything**, including objects created outside Laravel — including the `vec0` and FTS5 tables on a SQLite file we have not migrated yet. Never point it at a real data directory.
- **The per-row user-local cron in `scheduled_items` is domain state.** Laravel's scheduler is statically defined in `#[schedule::tasks]` and every time is UTC. Keep the DB-driven poller as *one* scheduled task that reads `scheduled_items` and fires — do not try to express 26 user-defined recurring schedules as Laravel schedule entries.
- **`db::query!` does not validate SQL against the live schema at compile time**, despite the marketing. Only model column descriptors and the `create!`/`update!`/`row!`/`joined!` macros are compile-checked. Every raw-SQL migration and every hand-written search query needs a real test.

### 6.6 Pass 1A acceptance

1. `rust/app/database/migrations/` holds the files above; `build.rs` watches the directory.
2. `migrate` builds the full schema on SQLite — including the FTS5 and `vec0` virtual tables, which is the one file that must run outside the transaction.
3. `migrate:status` reports a clean, in-order ledger.
4. A `#[laravel::test]` that boots the app, refreshes the database and round-trips one row in every table. **Note the SQLite cost here:** Laravel's per-test numbered database copies (`laravel_test_1`, `laravel_test_2`, …) are PostgreSQL/MySQL only. On SQLite the test harness falls back to a single never-committed transaction, so **the suite runs serially** and sequence state is not reset. Expect the test run to be slower than the Python one until that is worked around.
5. No reference anywhere in `rust/` to `schema.sql`, `VersionedDatabaseService` or `migrations/runner.py`.
6. Every raw-SQL search statement has at least one test, because `db::query!` does not type-check SQL text and the FTS5/`vec0` DDL is invisible to the schema builder.

---

## 7. Pass 1B — the API endpoints

Goal: the 55 mounted controllers become Laravel handlers in `src/routes/api.rs`, with Laravel's validation, auth, pagination and error machinery replacing the `Endpoint`/`Action` base classes.

### 7.1 The good news

Chalie's contract is already close to Laravel's. Handlers are plain functions, paths are declared in exactly one place, request and response contracts are typed, errors are raised rather than hand-built, and there is an import-time guarantee that no declared controller is unmounted. Laravel reproduces all four properties natively and strengthens two of them: routes are keyed by handler function identity, so a rename is compiler-propagated; and a validated struct **must** declare `anyone` / `authenticated` / `authorize(..)` or it does not compile, so authorisation stops being implicit.

### 7.2 Direct translations

| Chalie | Laravel |
|---|---|
| `Endpoint(slug)` → `/api/{slug}/all`, `/api/{slug}/<id>` | **`resource!(handlers::x)`**, per the RESTful decision in §7.4. `GET /api/{slug}` replaces `/all`; `GET`, `POST`, `PATCH`, `DELETE /api/{slug}/{id}` replace the verb-overloaded paths |
| `Action(slug, verb)` → `/api/{slug}/{verb}` and `/…/<id>` | true actions stay as explicit `route::post("/api/{slug}/{verb}", …)` alongside the resource. The `-1`-means-create **sentinel dies**: creation becomes a real `POST /api/{slug}`, and `POST /api/{slug}/{id}` becomes whatever verb it actually performs |
| `slug` doubles as the URL | **no longer true.** Routes are keyed by handler function identity, so the slug becomes the handler module name and a rename is compiler-propagated rather than a string edit |
| `id_type` coercion, `id_converter = "path"` | typed path extractors; `{path:.*}` for slash-bearing ids like a file path |
| pydantic request DTOs | `Valid<T>` as the **last** handler argument; `Sometimes<T>` for PATCH-style partials; `#[transform(lowercase)]` to normalise before `unique` rules |
| `max_limit = 100` | validated `limit` with a max rule, then `paginate(limit)` |
| `EndpointError` family + envelope | one `#[derive(Status)]` error enum with per-variant codes, registered via `errors.status::<T>(code)`, plus a single `.render(..)` that emits Chalie's existing JSON envelope shape |
| `@responds(Dto)` swagger bridge | no equivalent yet in v0.1 docs; OpenAPI generation is **not** a Laravel-for-Rust feature I have seen. Accept losing swagger, or generate it out-of-band from the DTO structs |
| `flask_cors` + `deployment_domain` | `src/config/cors.rs` |
| `after_request` headers | `SecurityHeaders` global middleware, already in the default stack |
| preflight-login `before_request` | a `VaultSealed` middleware; note global middleware runs **before routing**, so it cannot be excluded per-route — put it on the `api`/`web` groups instead |

### 7.3 Auth translation

- **`users` is now a real Laravel model** (per the §4 identity decision), so `Authenticated<User>`, `Auth<User>`, policies, password reset and `remember_token` all apply directly to the account. Only **wrapper tokens** stay a custom guard over `wrapper_tokens`.
- `require_auth` → an `api` middleware group. Cookie session becomes Laravel's session + `Auth<User>`; `g.wrapper_id` becomes a request extension set by a `BearerWrapper` middleware reading `wrapper_tokens.token_hash`.
- `cookie_only_methods` → attach the wrapper-rejecting middleware to those specific routes, so a bearer token gets the same enveloped 403 it does today.
- The sealed-vault gate → a middleware that 401s until sign-in, with `/health`, `/ready` and `/api/auth/*` outside the group.
- **Gap to verify:** the v0.1 docs read so far cover session auth, guards, policies, social login, password reset and email verification, but I have seen no Sanctum-equivalent for long-lived API bearer tokens. Wrapper tokens will likely stay a custom guard over `wrapper_tokens`. Confirm before writing it.

### 7.4 The wire contract — **RESOLVED: option 2, go RESTful now**

**Decided by Dylan, 2 Dec 2026.** Chosen over the recommendation to keep paths verbatim.

Chalie's URLs are not REST: `GET /api/lists/all`, `POST /api/lists/4` where `-1` means create, `GET /api/lists/items/4`. We are replacing them with the seven standard verbs in pass 1 rather than a later one.

**What that commits us to:**

1. **No route-for-route diff against Python.** §2.2 stops being a mirror of today's surface and becomes a mapping table: Python path → Rust path → handler. The comparison test for pass 1 is behavioural (same request shape in, same envelope out), not path identity.
2. **Three clients change in the same pass as the port** — the chat bundle, the Brain bundle, and the wrapper/paired-device API. Nothing may assume the old paths. The wrapper contract is the one with external consumers, so it gets documented explicitly when its routes are written.
3. **The `-1` create sentinel is deleted, not ported.** Same for verb-overloaded `POST` where the body decides the operation.
4. **Nested resources stay nested**: `/api/lists/items/{id}` becomes `/api/lists/{list}/items/{id}` or a flat `/api/list-items/{id}` — decide per group when writing it, `resource!` handles both.
5. **`route:list` becomes the source of truth** for the new surface, and it is the artifact the frontend work is written against.
6. **No compatibility shim is planned.** If one turns out to be needed for the wrapper API, that is a decision to raise before writing it, not after.

### 7.5 Response envelope

Chalie wraps every success in `{"result": …}` plus a `pagination` block, and every failure in one error envelope. Laravel's paginator serialises to its own shape. Two choices: keep Laravel's shapes and change the frontend, or write a thin response wrapper that reproduces today's envelope.

**Still reproduce the envelope for pass 1** — it is one function, and all the error semantics live in it, so rewriting it alongside the paths loses the behavioural comparison.

**Flagging, not re-deciding:** having chosen REST paths in §7.4, keeping a `{"result": …}` body is a half-move — idiomatic URLs wrapped in a legacy body. The envelope is now a deliberate legacy rather than a permanent shape, and moving to Laravel's paginator and response shapes is a clean pass-2 task, best taken at the same moment the frontend is rewritten against the new paths. One change, one client break, not two.

### 7.6 Realtime

- `/ws` fan-out (tool frames, live pill, asks, connection status) → Laravel broadcasting + Reverb: `#[derive(Event)] #[event(broadcast(private = "…"))]`, channel authorisation in `src/routes/channels.rs`, and — if the frontend moves to Inertia — live props with `inertia::on(&event)`. Note Echo needs `namespace: false` and dotted event names need a leading dot.
- **`/ws/browser/<tab_id>` is not a good fit for Reverb.** It is a bidirectional socket carrying input events *into* the server (key, mouse, wheel, size) for the interactive browser hand-off. Reverb is pub/sub. This has to stay a raw WebSocket upgrade handler on the Axum side of the app. Not yet verified that Laravel-for-Rust exposes a route-level WS upgrade — **explicit gap in the docs read so far.** Flagging, not guessing.

### 7.7 Pass 1B acceptance

1. `src/routes/api.rs` mounts all 55 controller groups; `route:list` matches the §2.2 **mapping** table — the new REST paths, not today's literal ones.
2. Every handler's request type is a `Valid<T>` with an explicit authorisation declaration.
3. Typed error enum reproduces the current envelope for 400/403/404/405/422.
4. `#[laravel::test]` coverage per group — at minimum the same happy path each Python REST test covers.
5. `broadcast::fake()` assertions wherever a turn frame is emitted.

---

## 8. Iteration ladder

| Pass | Scope | Done when |
|---|---|---|
| **1** *(this one)* | `rust/` + this plan. Migrations and the REST-shaped API skeleton | §6.6 and §7.7 both green |
| **0** *(spike, run in parallel with pass 1 — de-risks option B)* | A throwaway Laravel-for-Rust app on SQLite that loads `vec0`, creates a `vec0` virtual table in a migration, and runs one KNN query through `db::query!` — **scoped to the four lanes actually read in production** (`memory_map_cues_vec`, `scheduled_items_vec`, `data_graph_key_vec`, `data_graph_value_vec`) plus one write path. A third leg reproduces whatever `ALTER TABLE` form triggers the `"no such module: vec0"` failure documented in `backend/migrations/connection.py` — note `backend/schema.sql` has **zero** `CREATE TRIGGER`, so the exact reproducer is TBD pending §12.19's extension-loading audit (wave B) | Extension loads and all legs work. **If it fails, §4 reopens.** See the hazard in §9. Sharpened by §12.19: spike 0a no longer has to prove six vector tables, and on a shipped Mac it must also be proven **inside a signed, hardened bundle** (§12.18) |
| 2 | Models + query layer: one model per table, typed relationships, policies replacing `policy` table reads where they are Laravel-native | Handlers read models, not raw SQL |
| 3 | Auth: `users` model, guards, sealed-vault middleware, wrapper tokens | Login/logout/session survive a restart |
| 4 | Config, container bindings, logging, config files replacing runtime_config | App boots and self-reports on `/health` |
| 5 | Queues + scheduler: cron poller, background jobs, `#[schedule::tasks]` | A scheduled prompt fires on time |
| 6 | Broadcasting + Reverb replacing `/ws`; browser hand-off as a raw WS route | The chat renders live tool frames from Reverb |
| 7 | HTTP client + provider layer — **Anthropic / OpenAI / Gemini / Ollama.** ~~Strata~~ removed: `strata.py` raises `ImportError` on import, is untracked, and is new since our base (decision 15, §12.21). Recommend its own pass behind a `ProviderClient` trait, per decision 16 | A turn completes end to end |
| 8 | Memory, search and vectors on SQLite — **port, not retire.** Per §4, `SearchExpanderService`, the FTS5 cursors and `indexed_at` survive into v2. Scope is narrower than first written: four live vector lanes, three live FTS tables, and **four dead companions awaiting decision 20** (§12.19) | Recall works |
| 9 | Snapshot export/restore — a near-straight port, since the single-file database survives | Time-Machine round-trips |
| 10 | Move out of `rust/`, cut over, bump `VERSION` to **2.0.0** | Chalie runs on Rust |

**Amended by §12, 3 Dec 2026.** Four changes, none yet folded into the rows above except where noted, because three depend on decisions in §12.8:

- **Pass 0 is two spikes, not one** — 0a `vec0` through Laravel's SQLite driver, 0b a raw Axum WebSocket upgrade route coexisting with Laravel's router and middleware. See §12.7. Both are *verified absences* in the docs corpus, not guesses.
- **Three scopes have no row at all today:** the **desktop/Tauri sidecar** story (decision 7), the **five message transports and the Home Assistant inbound socket** (decision 11), and the **local AI stack** (voice in/out, vision, embeddings on onnxruntime). Passes 11–13 should be created once those three decisions are answered. Also note pass 4 currently claims the app "self-reports on `/health`" — `/health` **and `/ready`** are a wire contract with the shipping desktop app, so they are pass-1 surface, not pass-4 nice-to-have.
- **A fourth unowned scope — the harness the ladder assumes exists.** There is no green Rust test gate to port onto and no green Python one to port *from*: no CI job runs the 821 tests. The Rust gate (`cargo fmt`, `clippy -- -D warnings`, `cargo test`, coverage, a per-platform install-verify for the shipped binary) is **authored from scratch**, and it has to exist the day the first file lands under `rust/`, or pass 2 onward is unverifiable. Measured detail in §12.17.

---

## 9. Known hazards carried forward from the docs

- Crate is **laravel-rust v0.1**. Features are behind optional Cargo flags. No page calls itself beta, but 0.x plus "Inertia client 3.11 or later" is the maturity signal.
- **NEW, and the most serious find of this pass — sqlite-vec on SQLx is undocumented.** Laravel for Rust's database layer is built on **SQLx** (`database.md`, line 38). Across the full 65-page corpus there is **no mention of `load_extension`, no mention of `sqlite-vec`, and no mention of `CREATE VIRTUAL TABLE`**. The SQLite connection URL only exposes `mode`, `journal_mode`, `synchronous` and `busy_timeout`. Chalie's own `migrations/connection.py` is explicit that this is not optional: a bare SQLite connection fails with *"no such module: vec0"* on any `ALTER TABLE … DROP COLUMN` that re-parses triggers, and on any statement touching a `*_vec` table — so the extension must be loaded **for schema DDL, not just for vector queries**. Under option B this means the `vec0` half of the decision rests on a capability the framework does not document. Three possible shapes, none verified: drop to a raw SQLx connection via `acquire` and load the extension there; drive the vec tables over a separate non-Laravel connection pool; or shell out through `laravel::process` (non-starter for KNN inside transactions). **This must be proven with a spike before pass 8 is trusted, and it is a live reason to reopen §4.** It also has a packaging tail: `vec0` is a C extension, so a `.dylib`/`.so` per platform must ship and be loadable at runtime — new for a product that today pip-installs `sqlite-vec`.
- Migrations are embedded at compile time; `build.rs` watch or silent skips. Missing a `mod` line in `src/lib.rs` silently skips the file **and every attribute in it**, with no warning. Both are our two favourite ways to lose an hour.
- `task::background` is not a queue substitute — no retries, lost on an unclean exit.
- Cache-store choice is load-bearing: scheduler overlap locks, `on_one_runner`, debounce, `queue:restart`/`pause` all need a shared store. The default memory store cannot coordinate across separate `schedule:run` processes.
- Redis queue: use a Redis database separate from the cache; no key prefixing, so separate apps need separate servers.
- Jobs: options are compile-time attributes that retroactively govern jobs already queued after a deploy. Renaming a job or workflow struct orphans in-flight work unless `name = "…"` is pinned. Missing model rows silently **delete** the job unless `fail_when_missing_models`.
- Workflows: never the memory store in production; pin `name`; steps must be idempotent; a wait token is not a secret.
- Broadcasting: registering a channel is not authentication — a callback returning `true` lets guests subscribe. Extracting `Authenticated<User>` 403s guests automatically.
- Views: template route names are handler module paths that rustc cannot check — the docs carry an explicit warning to cover views with HTTP tests.

---

## 10. Decisions — twenty-seven in total. Newest answers are **§16 (5 Dec)**: 19, 17, 20, 26 and 4 closed, 12 and 13 deferred past v2. **Read §10.1 first** — it is the whole ledger in dependency order — then §13, §14 and §16 for the deltas, which do not rewrite the rows below.

**Locked by Dylan, 2 Dec 2026:**

| # | Question | Answer | Where it lands |
|---|---|---|---|
| 1 | Database engine (§4) | **B — stay on SQLite** | §4, §6.2, §6.3, §6.4, and passes 8 and 9 of the ladder. This also answers the old "is a portable single-file database still required?" question: **yes** |
| 2 | `master_account` → `users` (§4) | **Yes, promote it** | §6.2 identity migration, §7.3 auth translation |
| 3 | Wire contract (§7.4) | **Go RESTful now** | §7.2, §7.4, §7.7 |

**Still open — neither blocks pass 1:**

4. **Swagger.** The `Endpoint` base generates an OpenAPI doc today; Laravel for Rust has no OpenAPI generation in the v0.1 docs. Accept losing it, or generate it out of band from the DTO structs. Worth deciding before pass 2, when the DTOs get written.
5. **Frontend.** Do the chat and Brain bundles stay as they are, or does v2 move to Inertia so live props become native? Now more load-bearing than it was: decision 3 means the bundles have to change anyway, so the cost of moving them to Inertia in the same pass is lower than it looked in the first draft of this plan. **Corrected by §12.3: the bundles are Vue 3.5, not React** (interface 31,375 LOC with no router at all, brain 5,717 with 20 routes, shared 2,403 consumed as source), and Flask serves their built output itself, so this decision also decides who owns the six static routes. Restated as decision 10 in §12.8, because the one Inertia feature we actually want — live props — is documented React-only across all 65 pages. Now more load-bearing than it was: decision 3 means the bundles have to change anyway, so the cost of moving them to Inertia in the same pass is lower than it looked in the first draft of this plan.
6. **Is sqlite-vec actually loadable under Laravel for Rust?** Not a preference — an unknown. Decision 1 assumes we can create and query `vec0` virtual tables through the framework's SQLite driver, and the v0.1 docs never mention extension loading at all. This is **the only open item that could undo a locked decision**, so it is pass 0 in the ladder rather than a note in the margin. Nothing about passes 1A and 1B is blocked by it: the 37 real tables and the 55 controllers are independent of the vec story. *(Sharpened 3 Dec: under §12.15 shape B this spike must pass twice — creating `vec0`/FTS5 inside a migration, and on a file another connection then ATTACHes.)*

**17–19**, raised 3 Dec by the config, identity and storage audits in §12.13–§12.15:

17. **`deployment_domain` and `ssl_enabled` — config, or database rows?** They are rows purely so the System page can change them and then restart the process. In Laravel, CORS and TLS are config and middleware concerns — and the session cookie's `secure` flag is derived from one of these rows on every login. Keeping them as rows means `TrustHosts` and the TLS context must read live DB state per request, which is the opposite of how Laravel resolves config.
18. **Which upgrade model — A, B or C (§12.15)?** This decides whether the §6.2 initial migration runs once against one long-lived file, or against a fresh per-release file that a slimmed carry service then populates. Upstream of pass 1A's file layout, the release and installer scripts, the snapshot-restore pass, and spike A's wording. **Shape B is the recommendation.** Shape A is what the first draft of this plan assumed by silence, and A costs two releases of working downgrade plus the corrupt-table isolation that was learned the hard way in 1.3.0.
19. **Does v2 stay single-account, or do we pay for `users`?** Decision 2 promotes `master_account` to a `users` table — cheap as a rename, expensive as a feature. The schema has **zero** user columns across 37 tables, `vault_config CHECK (id = 1)` puts one key over the entire database, `auth_sessions` carries no principal, and there is no rotation path at all because the master password *is* the vault key. A single-user v2 is entirely coherent for a desktop product and needs saying out loud: it decides whether pass 1A's identity migration is a one-row table with no rotation surface, or Laravel's reset and verification stack switched on.

### 10.1 The whole ledger, in the order they should be answered

Twenty-seven decisions, gathered from §0, §4, §7.4, §12.8, §12.13, §12.14, §12.15, §12.22, §12.23, §13 and §14 into one place, ordered by dependency rather than by number. **Rows 19, 17, 4, 12 and 13 below are superseded by §16** — 19 stays single-account, 17 is config with a dashboard write path, 4 loses Swagger, 12 and 13 move past v2. Each is answered in one line here; the argument lives in the linked section.

| # | Question, abbreviated | Status | What it gates |
|---|---|---|---|
| 6 | Does `vec0` load at all through Laravel's SQLite driver? | **UNKNOWN — spike 0a, not a preference** | The standing of decision 1. The only open item that can undo a locked decision (§12.7) |
| **18** | Upgrade model A, B or C | **LOCKED by Dylan, 4 Dec — none of the three: option D, Laravel migrations in place + one rolling file-copy safe-keep (§12.27)** | Unblocks pass 1A. Kills the copy-forward; makes spike 0a mandatory before any migration file is written |
| 8 | Single-process forever, or server + queue worker (+ Reverb)? | **OPEN — head of the desktop chain** | All 13 process-global rows in §12.4, the broadcast driver, decision 7, the meaning of "alive" in §12.9, and it pulls against the single-file file model in decision 1 |
| 7 | Rust server as Tauri sidecar, or keep the `curl \| bash` installer? | **OPEN — largely follows from 8** | `install.rs`, `server.rs`, `watcher.rs`, `commands.rs`, the pidfile contract, and the desktop/TLS contradiction in §12.14 (§12.2, §12.9) |
| 19 | Stay single-account, or pay for real `users`? | **OPEN** | Whether the identity migration is a one-row table with no rotation surface, or Laravel's reset/verification stack switched on (§12.14) |
| 17 | `deployment_domain` / `ssl_enabled` — config or DB rows? | **OPEN** | `TrustHosts`, the TLS context, and the cookie `secure` flag that currently locks the desktop app out when TLS is on (§12.13, §12.14) |
| 10 | Keep the Vue SPA, or go Inertia? *(restates 5)* | **ANSWERED — keep the SPA. Awaiting Dylan's lock, which also closes 5** | Who owns the six static routes, and whether `brain` gets its own later Inertia pass (§12.11) |
| 9 | Does `/ws/browser/<tab_id>` survive into v2? | **OPEN — needs spike 0b first** | Whether an undocumented raw-Axum upgrade route must exist at all; the only NO-FIT realtime item (§12.7) |
| 4 | Swagger — regenerate out of band, or accept losing it? | **OPEN** | Decide before pass 2, when the DTOs are written. Not a pass-1 blocker |
| 11 | Who owns the five message transports in the ladder? | **OPEN** | 5,419 lines, including the Home Assistant inbound socket that is neither a job nor a schedule (§12.5) |
| 16 | Who owns the 7,472-line provider layer, behind what boundary? | **OPEN — own pass behind a `ProviderClient` trait** | The one scope rule one has nothing to apply to; expect no line-count reduction here (§12.10) |
| 14 | OCR: reimplement over raw `ort`, or keep a Python sidecar for OCR alone? | **OPEN** | Desktop packaging as much as backend: a sidecar has to be shipped, signed and notarised too (§12.10) |
| 15 | `strata.py` and `providers.dimensions` — finish, delete, or carry? | **OPEN — settle before the first port-forward merge** | `strata.py` raises `ImportError` on import and is *new since our base*, so it arrives on the first merge (§12.10) |
| 12 | Developer ID, notarisation, entitlements, updater, single-instance guard? | **OPEN** | Whether the desktop app keeps shipping ad-hoc-signed with hardening off (§12.2) |
| 13 | Windows and Linux in v2, or stated as v2.1? | **OPEN** | Today zero code paths and five Unix-only assumptions; but §12.13 says the real gate is filesystem layout, not identity |
| **21** | **Inbound MCP: keep an unauthenticated wildcard-bound listener, or add a credential / bind loopback / default the channel to deny?** | **OPEN — urgent, and for a reason unrelated to the port** | Nothing in pass 1. Everything in the security cross-cut, and the shape of the MCP mount (§12.22) |
| **22** | Do we accept a third-party MCP crate at all — the first explicit exception to rule one — and does MCP keep its own port or mount on the app router? | **OPEN — `rmcp` recommended** | Whether the whole `McpListener` subsystem is deleted or reimplemented, and whether `mcp_tools` becomes a second registered connection (§12.22) |
| **23** | Policy seed vs the drifted live table: ship the seed, carry the drift, or build the versioned-default mechanism the Python never had? | **OPEN** | The seed data inside the initial migration, and whether a fresh v2 install is quietly stricter than today (§12.22) |
| **24** | Fix the vector-freshness gap and the `scheduled_items` hole in v2, or carry both? | **OPEN** | Pass 8's tick design, spike 0a's metric, and whether `indexed_at` is added to `scheduled_items` in the initial migration (§12.23) |
| 1–3 | Engine = SQLite · `master_account` → `users` · go RESTful | **LOCKED by Dylan, 2 Dec** | Already propagated through §4, §6, §7 |
| **18** | Upgrade model | **LOCKED by Dylan, 4 Dec** — option D, in-place migrations + one safe-keep | §12.27, §14 |

**As of 4 Dec there is no open decision blocking pass 1A or 1B.** 18 was the last one and it is answered; the rest gate later passes or the desktop chain. What stands between us and the first migration file is now only **spike 0a** — cheap, runnable today, and the only thing that could still invalidate the locked SQLite answer. It must run before a migration is written, not after.

**One exception to that reassurance.** Decision 21 gates no pass, but §12.22 is the one finding in this document that is live on the running machine *now* — a wildcard-bound, unauthenticated agent listener on 8462 whose policy channel has drifted to zero `deny` and zero `ask` rows. It is not a porting problem. It is a reason to answer 21 before, not after, the port reaches MCP.

---

## 11. Where the reference material lives

Framework docs are mirrored locally as raw markdown — 65 pages, code blocks intact — at `~/notes/laravel-rust/raw/`. Every page also has a live raw twin at `https://laravel.com/rust/docs/<slug>.md`.

Reading notes, dense enough not to reopen the pages:

| File | Scope |
|---|---|
| `01-core-http.md` | structure, lifecycle, handlers, middleware, requests, responses, validation, errors |
| `02-data-console.md` | routing, database, queries, models, relationships, migrations, schema, factories, seeding, pagination, console, processes |
| `03-auth-security.md` | authentication, authorization, social login, passwords, verification, session, cookies, CSRF |
| `04-messaging-cache-storage.md` | cache, redis, filesystem, events, notifications, mail, sms, slack |
| `05-foundation-internals.md` | configuration, container, context, logging, tracing |
| `06-views-testing-ops.md` | templates, views, testing, Reverb server ops |
| `07-services-ops.md` | http-client, rate limiting, encryption, hashing, time, deployment |
| `async.md` | queues, workflows, tasks and ticks, scheduling, broadcasting, Inertia |

**Gaps in the docs read so far:** no 2FA page; no sidebar/index page; no API-token/Sanctum equivalent; no route-level WebSocket upgrade API; no OpenAPI generation; and **no SQLite extension-loading API of any kind** — no `load_extension`, no `sqlite-vec`, no `CREATE VIRTUAL TABLE` anywhere in the 65 pages. Each is called out where it bites above.

Inventory notes for **our own** codebase — subsystem audits grounded in absolute paths and measured `wc -l` counts — live at `~/notes/chalie-port/`. **Nine files, 448,611 bytes (438 KB)** on disk as of 3 Dec 19:10, no audits still running:

| File | Scope |
|---|---|
| `10-desktop-tauri.md` | the Tauri 2 macOS app, every file, the Rust shell module by module, packaging/signing/release |
| `11-frontend-vue.md` | **complete, 77 KB, 857 lines, 10 sections** — the three Vue workspaces, how Flask serves the bundles, routing and auth gates, API client, stores, client realtime. Its §10 is a self-audit: six of its own earlier figures did not reproduce, and three new gaps (15–17) were found. Corrections applied in §12.20 |
| `12-realtime.md` | every WS route, every push site, every client poll, every persistent outbound socket, the single-process pinning |
| `13-agent-runtime.md` | **sections 1–4 only, 29 KB, stopped 20:42 on 2 Dec** — ability registry, capabilities, tool contracts, the skills deletion. Its remaining half is `13b` below |
| `14-channels-media-providers.md` | **complete, 74 KB** — everything that talks to the world, the local-AI stack, and the provider layer behind §12.10 |
| `15-ops-build-crosscutting.md` | **sections 1–4, 61 KB, died at 07:22 on 3 Dec** — boot sequence, config and secrets, the instance/identity model, tests and CI. **Its §5 packaging/install/upgrade never got written**: §12.15's versioned-database findings came from reading `backend/services/versioned_database_service.py` directly, not from this file. Packaging, install, upgrade and backup are therefore **audit-unsourced** in this plan, and §12.17 covers what §4 did land |
| `13b-agent-runtime-core.md` | **§1 the turn loop complete, 21 KB, written 07:22 on 3 Dec** — the loop end to end, feed into §12.16. Delegation, the cron poller and memory are still unwritten |
| `17-memory-brain.md` | **complete, 51 KB, 379 lines, 3 sections** — the FTS5/`vec0` inventory with verbatim DDL, the whole write path companion by companion, and the index-sync/self-heal contract. Fed §12.19 (read map) and §12.23 (write path and sync). Includes a §3.8 citation correction against its own §2 |
| `18-mcp.md` | **complete, 75 KB, 504 lines, 8 sections** — inbound server, outbound client, the shared tool registry, schema generation, security, graded Laravel fit, what the plan must add, and an addendum reversing its own §5(d) after comparing the seed file to the live `policy` table. Fed §12.22 |

Two of these audits died mid-run and were re-scoped narrower, because the narrow scopes are the ones that finish. Each now appends after every section, so a crash leaves partial notes instead of nothing, and must verify its own byte count before it is allowed to report done. **Dispatch cadence is now capped at one or two concurrent agents**, per Dylan's correction on 3 Dec — the wide fan-outs were the ones crashing.

---

## 12. The unspecced surface — gap register

**Why this section exists.** A coverage grep over §0–§11 as written at 15:56 returned **zero** hits for `tauri`, `desktop`, `sidecar`, `dmg`, `signing`, `vue`, `vision`, `streaming`, `imessage`, `skill`. Thin-to-absent: `websocket`, `provider`, `channel`. Everything specced so far is the database and the HTTP API. **The unspecced surface is everything that is neither HTTP nor SQL — and it is most of the product.** §12 is the correction, in size order.

**Audit status as of 2026-12-03 00:15.** Full scope files live in `~/notes/chalie-port/` — `10-desktop-tauri` 23 KB **complete**, `11-frontend-vue` 24 KB **through §6**, `12-realtime` 38 KB **complete, with its own coverage verdict and eight open questions**, `13-agent-runtime` 29 KB **through §4**, `14-channels-media-providers` 21 KB **through §2 local AI, providers pending**, `15-ops-build-crosscutting` 8 KB **only §1 boot sequence**. Five agents are finishing the missing halves right now — local AI and providers, ops/identity/packaging, the sidecar verdict, the Inertia-vs-Vue verdict, and the turn loop plus MCP and memory. Where a verdict is pending it is marked as such, and each pending item names which of those five answers it.

### 12.1 Size check — what pass 1 currently covers

| Area | Measured size | Plan coverage before §12 |
|---|---|---|
| Agent runtime (abilities, capabilities, contracts, configs, tools, ACT loop, MCP in, services) | **~213 files / ~52,000 lines** of 70,348 | one line in pass 7, plus pass 5 for the queue side |
| The outer edge (message surfaces, media, local AI, providers, wrappers, clock, snapshot) | **187 files / 30,476 lines — 43% of the backend** | scattered, no owner |
| Frontend (three Vue workspaces) | interface **31,375**, brain **5,717**, shared **2,403**, desktop shell 1,024 | §7.6 mentions Inertia conditionally; nothing else |
| Realtime | 2 WS routes, **25** `Websocket.broadcast` sites, **14** `mp.push_websocket` sites, **8** client timers, **10** persistent outbound loops | §7.6 — directionally right, materially incomplete |
| Desktop app | **54 files / 9,389 lines**, of which **2,090 lines of hand-written Rust** in `desktop/src-tauri/src` | **absent entirely** |

**Do not add the 52,000 and the 30,476 together** — the two audits both count `services/`. They overlap; a de-duplicated union is not computed yet.

### 12.2 The desktop app — the biggest hole, and it is already Rust

`desktop/` is a Tauri 2 app: a Vue 3 first-run wizard (932 lines) over a **2,090-line Rust crate** — 10 modules, exactly 7 `invoke` commands, 2 Rust→JS events. It is the deployment constraint Dylan named, and the plan did not mention it once.

The load-bearing facts:

- **It bundles no server.** `install.rs:145` shells out to `curl -fsSL https://chalie.ai/install | bash` inside `$SHELL -i -l -c` — a *login* shell, specifically so Homebrew/pyenv Python is on `PATH` when launched from Finder. The server then starts as `~/.local/bin/chalie start` → `run.sh --port=31025 --host=0.0.0.0`, pid in `~/.chalie/chalie.pid`. The address is the compile-time constant `localhost:31025`: no registry, no port scan, no mDNS.
- **Readiness is a 480-second poll of `/ready` at 3 s** (`install.rs`, `server.rs:15-16`); `/health` any-2xx means "something is there", non-2xx means `NotChalie`. **`/health` and `/ready` are a wire contract with a shipping app**, not internal endpoints — §6.6 and §7.7 must preserve both with the same semantics.
- **Nothing ever stops the server.** No `chalie stop`, no `ExitRequested` handler anywhere in the crate. Close the window, the Python server stays up. A sidecar design must decide this deliberately.
- **`watcher.rs` (391 lines)** re-authenticates every 15 s against `/api/auth/status` using the cookie the *webview* holds, re-logs in with stored credentials, honours `429`/`Retry-After`, disarms while a human types, and silently restarts a local install that stopped answering. The app's whole self-healing story depends on three endpoints, one cookie name (`chalie_session`) and one port.
- **App state is one plaintext file**: `~/Library/Application Support/ai.chalie.app/config.json`, mode `0600`, atomic rename. **No keychain, no autostart, no updater, no single-instance guard.** Two launches = two watchers hammering a rate-limited login endpoint — a self-inflicted lockout.
- **Signing is ad-hoc**: `macOS.signingIdentity: "-"`, `hardenedRuntime: false`, **no entitlements file anywhere in the tree**. The consequence that matters most here: the app is **not App-Sandboxed**, which is precisely why it can `exec` a login shell and write `~/.chalie`. A sidecar plan inherits that freedom today — and loses it the day anyone adds a sandbox entitlement.
- **Windows/Linux: nothing.** Icons exist; there is no target, no code path, no stub. `/usr/bin/open`, `$SHELL -i -l`, `.process_group(0)`, `#[cfg(unix)] mode(0o600)` and the `curl | bash` installer each need a second implementation.
- **CI is one 65-line workflow** (`desktop-publish.yml`, `macos-15`, Apple Silicon only): no Rust toolchain step, no Cargo cache against a 40-minute ceiling, no universal binary, no checksum, and no smoke test that the built app launches. `install-verify.yml` exercises the installer, never the app.

**Sidecar feasibility — settled from the code (#194 crashed with nothing, so this was done directly).**

The fork is **not** "sidecar vs installer". It is **one process vs a process set**, and that breaks the existing contract either way:

- `installer/install.sh` models the server as **one PID**. `~/.chalie/chalie.pid`, `_is_running()` is a `kill -0` on that single number, `stop` is `kill -INT` on that single number (SIGINT being deliberately "the same signal Ctrl+C sends; the backend handles it and shuts its services down cleanly"), and there is an explicit comment refusing to clear the pidfile while the process lives, because that "hides a running Chalie and lets the next `start` boot a second one on the same database". `run.sh` writes exactly one pid.
- Laravel for Rust is **one binary with several subcommands**. The docs' cron line is literally `cd /app && ./app schedule:run`; `queue:work`, `reverb:start` and `schedule:run` are commands on that same compiled binary. So a desktop install is **one `externalBin` and two or three live processes of it** — mechanically a Tauri sidecar handles that fine.
- What dies is the **pidfile contract**. `status`, `stop`, `restart`, `_is_running`, the already-running guard and the SIGINT graceful path all have to become a process-set supervisor. `desktop/src-tauri/src/server.rs` (290 lines) and `watcher.rs` (391) both assume one answerable process on one port, and `watcher.rs` will *silently restart* an install that stopped answering — that logic has to learn about a partially-alive process set.
- `install.rs` does **not** spawn the server itself: it spawns `$SHELL -i -l -c`, lets the installer do it, sets `process_group(0)`, and sets `kill_on_drop` false for the start command with the comment "the command that starts Chalie is never killed with this app". A sidecar design **flips that ownership**: the host would own the children, and therefore inherits the shutdown problem §12.2 notes nobody has today.

Two genuine unknowns remain, one ours and one upstream:

- **Ours:** whether the queue worker can run in-process as ticks rather than as a second process. §9's hazard stands — `task::background` is not a queue substitute — so ticks only cover DB-mediated, idempotent work. A separate `queue:work` process is the honest default, and Reverb's presence store pushes the same way, which collides head-on with locked decision 1's "keep it a single file".
- **Upstream:** Tauri 2's exact sidecar requirements — `bundle.externalBin` naming with the target triple, the `shell:allow-execute` scope entry in `capabilities/`, and whether an ad-hoc-signed app (`signingIdentity: "-"`, `hardenedRuntime: false`, no entitlements file in the tree) may exec an unsigned sidecar that itself `dlopen`s a `.dylib`. Checked against the current `tauri.conf.json` and `capabilities/default.json`: permissions are `core:default` and nothing else, so **today the app has no shell permission at all** — the installer path works because `install.rs` uses `tokio::process::Command` directly, not the Tauri shell plugin. A sidecar via `Command::sidecar` would need a scope entry that does not exist yet. Verification of the upstream rules is running as #199.

**Consequence for the decision order: 8 is upstream of 7.** If v2 is single-process, a sidecar is clean and the supervisor is trivial. If v2 is server + worker + Reverb, the process-set problem lands on the *installer* too, and sidecar-vs-installer stops being the interesting question. Answer 8 first; 7 largely follows from it.

### 12.3 The frontend is Vue, not React — and Flask is the web server

§10 decision 5 asks the Inertia question as if the bundles were React. **They are not.** Three pnpm workspaces, all Vue 3.5:

- `frontend/apps/interface` — **31,375 LOC**, Pinia, **three HTML entry points** (`index.html`, `login/`, `on-boarding/`), and **no `vue-router` dependency at all**: moving between those three is a hard navigation, 23 call sites. The chat app is not a routed SPA; it is three documents.
- `frontend/apps/brain` — **5,717 LOC**, vue-router with **20 route records / 22 view components, all statically imported**, served under base `/brain/`, session-gated server-side before any JS runs.
- `frontend/packages/shared` — **2,403 LOC**, consumed as **raw TypeScript source** by both apps *and by `desktop/`*. No build step, and no pre-compiled JS artefact anywhere in the frontend.
- Tests: **60 files / 15,554 LOC** in interface alone (Playwright + Vitest), 6 files in brain.

And the fact that changes pass 1B's scope: **there is no CDN and no reverse proxy in the shipping product.** Flask serves the built Vite output itself — six static routes, a deliberately last-registered SPA catch-all, `no-store` on HTML, `immutable` one-year on `assets/*`, and a `mimetypes.add_type` workaround at import time because the Windows registry returns `text/plain` for `.js`. "The server is a JSON API" was never the whole story: **it is also the asset server**, and Laravel has to take over those six paths plus the exact fallback ordering. Silent in §7.2 and §7.7.

Two consequences for pass 1B. **The `dist/` is committed to the repo** — the drift log in §1 shows a release commit whose diff is mostly renames of content-hashed asset files — so the Rust side inherits a checked-in, already-hashed asset tree and its cache headers, not a build pipeline to own. And **the surface is still moving underneath us**: the only commit on `rc-1.4.0` since we branched touched four `interface` components and added a 187-line browser spec. Any Rust route table frozen against the frontend today needs the §2.2 mapping table refreshed at each rebase, not just the schema inventory.

The mac-app constraint bites here too: `desktop/` is **not self-contained** — it imports `../../frontend/packages/shared/src/...` directly, so `pnpm tauri build` requires the whole monorepo checkout.

**Decision 10, resolved against the corpus directly.** Grepping all 65 mirrored pages: `@laravel/echo-react` appears **nine times**, `@laravel/echo-vue` **zero**. There is no Vue echo wrapper anywhere in the Laravel for Rust docs. But that is a narrower gap than "live props are unavailable to Vue":

- The **streaming** hooks *do* have a Vue twin — `@laravel/stream-vue` appears three times alongside `@laravel/stream-react`, covering `useStream`, `useJsonStream` and `useEventStream` (`responses.md`). Moot for us, since §12.4 confirmed there is no SSE in the backend to replace — but it shows the framework is not Vue-hostile by design.
- Inertia is explicitly Vue-supported on the server side: `inertia.md:38`, "each handler renders a React, Vue, or Svelte page component"; `inertia.md:74` defers "Vue or Svelte adapters" to the upstream Inertia v3 docs.
- Live props are a **server-side** mechanism. `.live(inertia::on(&event))` writes a channel name and an event name into the page payload; the client's only job is to subscribe and issue a partial reload. The documented *client glue* — `@inertiajs/react/echo`, `createInertiaApp({ live: echo() })` — is React-only in these pages, but `laravel-echo` and `pusher-js` underneath it are framework-agnostic npm packages.

Honest verdict: **live props are reachable from Vue, with hand-wired glue that Laravel does not document or support at v0.1.** Decision 10 moves from "the one feature we want may not exist for us" to "it exists, we own the glue, and a framework bump can break it". Budget that glue as a pass-6 spike, not as a blocker on pass 1.

### 12.4 Realtime — §7.6 has the right shape and incomplete substance

`~/notes/chalie-port/12-realtime.md` is complete, and it corrects five things:

1. **There is no SSE anywhere in the backend.** Zero hits for `text/event-stream`, `EventSource`, `StreamingResponse`. `api/__init__.py:295` says it outright: *"WebSocket endpoint (replaces SSE for chat + drift)"*. §7.6 lists `Streamed::channel` and `EventStream` as replacements **for a requirement that was deleted a while ago.** Strike those rows; nobody should build a streaming layer for nothing.
2. **`/ws` is fire-and-forget, server→client only** — the sole inbound frame is `pong`. That is what makes Reverb a genuine fit, and it is a far stronger argument for pass 6 than the plan currently makes.
3. **`Websocket.broadcast` is unaddressed fan-out**: a class-attribute `set` plus one lock, **no user id, no room, no filter**, 25 call sites. The `channel=` in the payload is a *routing key*, not a subscription channel. Named private channels would not be a port, they would be a **fix** — today a second user would see everything.
4. **Two correctness contracts are unowned**: `_atomic` defers every frame until *after* the transaction commits (`message_processor.py:414-429` — emit inside a transaction and a surface refetches pre-commit state), and the `broadcast_as` gate (`BROADCASTS_STATE` and `type_value() is not None`) is what keeps internal delegate turns off the wire — and one service already bypasses it. Neither has an acceptance criterion in §7.7.
5. **Broadcasting is a precondition for splitting the process, not a pass-6 nicety.** `websocket.py:90-91` returns early when the local socket set is empty: move queue workers out of the API process *before* switching the broadcast driver and every worker-originated frame vanishes **with no error at all.**

The hard item stays hard, and is now **confirmed rather than speculative**: `routing.md`, `handlers.md`, `middleware.md` and `websockets.md` contain no `upgrade`/`websocket` API at all, only Reverb/Echo prose. There is **no route-level WebSocket upgrade** in the 65-page corpus, and `/ws/browser/<tab_id>` (key/mouse/wheel/size in, JPEG out, with an `Origin` allow-list on top of the cookie) cannot be Reverb, which is pub/sub. Passes 1A and 1B are unaffected, but **pass 6 rests on an undocumented capability.**

Two Reverb features worth taking outright: **cache channels** (`cache-*` replays the last event to a new subscriber — exactly what a late-joining tab needs for `agent_changed`, and the screencast's still-frame seed) and **presence channels** (an honest watcher count, replacing both the `tab.viewers` refcount and the "is anyone even listening" early return).

**Chalie is single-process by threading, not by design** — and it is honest about it. `12-realtime.md` §5 lists **13 pieces of process-global state** that break silently at two workers: the socket registry, the `_waiters` futures, `_tabs`, `_SESSIONS`, the browser pool, the MCP listener's port ownership, the HA link and its message-id counter, the in-memory write queue in front of SQLite, `runtime_config`'s per-process dict, the `MemoryStore` keyspaces, and per-process circuit breakers plus rate-limit stamps (**two workers = double the real provider request rate, and each breaker lies**). Only the DB-mediated primitives already scale: `cancel_requested`, the `message_queue` table, the `settings`-row desired state for the MCP listener. So §9's cache-store warning is not optional prep — it is the precondition for §7.6.

Two more contracts nobody wrote down: the **keepalive numbers** (server pings after 60 s silence, screencast after 30 s, client stale-threshold 90 s) are a wire contract that must be *deleted* when Reverb takes over, not ported; and three `WsPushType` values — `capability_alert`, `task`, `intent` — have **no producer anywhere**, so a port written from the frontend types will resurrect dead wire types.

**Open question 8 from that audit is now closed.** Checked against both branches, not just the base: `frigate`, `mqtt`, `esp32`, `esphome`, `whatsapp`, `discord` return **zero backend files** on `origin/rc-1.4.0` *and* `origin/main`. `slack` returns one hit — a docstring in `tests/test_delegate_turns_window.py:7`, no code. `camera` returns one hit — a binary search-provider asset under `backend/tools/search/assets/`, no code. So the §4 persistent-outbound-socket inventory is **complete at five surfaces**, and the camera / Frigate / ESP / MQTT row is confirmed dead rather than "missing from this checkout". The brief was not written against a different tree — those subsystems were never in this product, and nobody should budget a pass for them.

### 12.5 The agent runtime — ~52,000 lines with almost no Laravel shape

The largest scope in the product and the one with the least framework fit. Measured at the base:

| Tree | Files | Lines |
|---|---|---|
| `abilities/` | 68 | 13,690 — 55 concrete abilities + 13 framework modules |
| `services/` | 125 | 22,674 (≈11,000 turn, provider, dispatch, memory, MCP, policy) |
| `capabilities/` | 24 | 5,419 — five plugins: mail 2,881, ubiquiti 697, telegram 591, home 563, imessage 252 |
| `contracts/` | 51 | 3,278 — the **tool** DTO layer, not HTTP DTOs |
| `configs/` | 25 | 1,671 — channel prompt configs + 9 enums |
| `controllers/message_processor.py` | 1 | **1,627 — the ACT loop** |
| `mcp_server/` | 2 | 294 |

Three findings the plan does not yet carry:

- **Discovery is dynamic and Rust has no equivalent.** The ability roster is a side effect of module import order via `__subclasses__()`; each ability is a process-wide singleton re-instantiated per turn to bind the message processor. In Rust this becomes an explicit `const` table, a `linkme`/`inventory` linker section, or a build-script scan. Either way the **three load-time validations** (missing name, duplicate name, discoverable-without-category) and the alias-collision raise must be re-implemented as a boot assertion or a `#[test]` — the compiler will not hand them to us. Same for the five capability plugins: `manifest.yaml` still earns its keep as the Brain UI's credential-form contract, but the `entry_class` string indirection dies.
- **"Channel" means two unrelated things, both in the code we are porting.** `configs/channels/` are the **LLM prompt/agent channels** a turn runs on (one audit counts 13 modules, the other 14 configs — reconcile before writing Rust config sections). `capabilities/` are the **message transports**. §7.12 must forbid one Rust word covering both, or the port will confuse a provider tier with Telegram.
- **Tool DTOs are a separate layer from HTTP DTOs** — 43 `ParamBag`s, a parameter-name registry with key healing, and JSON schema generated at exactly one `@typing.final` site that also injects the framework's `act_summary` field into all 55 tools so no subclass can opt out. Most of it becomes `serde` + `#[derive(Validate)]`; the single non-overridable schema function has to stay a deliberate convention, because Rust won't enforce that either.

*Pending, 3 Dec: the **turn loop is now written** — §12.16, fed by `13b-agent-runtime-core.md` §1. The `#[workflow]` deterministic-replay model and a non-deterministic LLM act loop do not mix, and §12.16 settles it: a turn is not a durable job, it is an interactive cancellable computation. **Still pending:** delegate orchestration and its `wait_for` semantics, the cron poller's scheduling surface, the per-query memory/Brain map (which FTS5 or `vec0` companion answers each search — the audit that decides whether the §4 SQLite lock survives real vector load), and MCP in both directions.*

### 12.6 A deletion nobody specced: skills are already dead

At **ten hours before the baseline**, skills were removed — **168 files, 5,198 deletions**, including `SkillsView.vue` (405) and `api/skills.ts` (75). The Brain page, its endpoints, the after-turn suggestion channel and the playbook index are all intentionally gone.

1. **Do not port skills.** v1.3 docs, the installer and older snapshots still describe them. This is the single largest unspecced deletion available, and a `make:skill`-style generator would otherwise look like a natural pass-5 artefact.
2. **Vestigial vocabulary survives in the code we *are* porting** and will mislead a Rust port: `_SKILL_TAG_RE` / `_unwrap_skill_tag` in `services/rich_media_parser.py:142-161` is the *tool-envelope* unwrapper; `abilities/home.py`, `email.py`, `ubiquiti.py` say "innate skill" in docstrings; `list.py:250` and `schedule.py:63` log under `[LIST SKILL]` / `[SCHEDULER SKILL]`. Rename all of it to *ability* / *tool envelope*.
3. **One live data hazard.** `migrations/migration_009_system_kind_split.py:42` still discriminates `data_graph` rows with `source NOT LIKE 'skill:memory:store:%'` — a prefix the deleted memory skill wrote. **That predicate must survive into the Rust memory-tables migration**, because existing databases contain those rows even though the code that wrote them is gone.

### 12.7 Pass 0 grows from one spike to two

| Spike | Question | What failure costs |
|---|---|---|
| **0a** | Can `vec0` load, and can a virtual table be created and queried through Laravel's SQLite driver? | reopens decision 1 |
| **0b** | Can a raw Axum `WebSocket` upgrade route be registered alongside Laravel's router and middleware, and does it see the session cookie? | reopens pass 6 — or we drop the browser hand-off from v2 |

Both are cheap, both are load-bearing, and both are now **verified absences** in the corpus rather than guesses.

### 12.8 Ten new decisions, none of which block pass 1

| # | Question | Why it can't wait forever |
|---|---|---|
| 7 | Does the Rust server ship as a **Tauri sidecar**, replacing the `curl \| bash` install path? | decides the shape of `install.rs`, `server.rs`, `watcher.rs`, `commands.rs`, `tauri.conf.json` — and whether the installer survives at all. **Narrowed by §12.2: the sidecar mechanics are fine, the pidfile contract is not. Answer 8 first and 7 largely follows** |
| 8 | Is v2 **single-process forever**, or server + queue worker (+ Reverb)? | all 13 rows of §12.4 hinge on it, and it interacts with decision 1: Reverb and a shared cache store both push toward a second process *and a second file*. **Now the head of the dependency chain — see §12.2** |
| 9 | Does **`/ws/browser/<tab_id>`** survive into v2? | it is the only NO-FIT realtime item and the sole reason an undocumented Axum upgrade route must exist |
| 10 | Decision 5 restated with facts: **keep the Vue SPA or go Inertia?** **ANSWERED in §12.11 — keep the SPA.** The React-only live-props evidence was true of the corpus but false as a blocker: `@laravel/echo-vue` 2.6.3 and `@inertiajs/vue3` 3.11.0 `./echo` exist upstream. Inertia is defensible for `brain` alone, in its own later pass. **Awaiting Dylan's lock; this also closes §10 decision 5** |
| 11 | Who owns the **five message transports** (mail/CalDAV/CardDAV, Telegram, iMessage, Home Assistant, UniFi) in the ladder — 5,419 lines, including the HA permanently-connected inbound socket that is neither a queue job nor a schedule |
| 12 | **Desktop signing and updates in v2**: Developer ID, notarisation, entitlements, an updater, a single-instance guard — or do we keep shipping ad-hoc-signed and keep telling users to right-click ▸ Open? |
| 13 | **Windows/Linux in v2, or stated as v2.1?** Today: zero code paths and five Unix-only assumptions in the shell |
| 14 | **OCR in v2:** re-implement the RapidOCR PP-OCR det→cls→rec pipeline over raw `ort`, or keep a Python sidecar for OCR alone? There is no maintained Rust equivalent, and the geometry code lives inside the Python library. A sidecar is a desktop-packaging decision as much as a backend one (§12.10) |
| 15 | **`strata.py` and `providers.dimensions` — finish, delete, or carry?** Both are dead; `strata.py` additionally raises `ImportError` on import and is *new since our base*, so it will arrive on the first port-forward merge. Settle both before that merge, and keep `providers.dimensions` out of the initial migration unless the embedding-provider idea is genuinely returning (§12.10) |
| 16 | **Who owns the 7,472-line provider layer in the ladder, and behind what boundary?** Laravel has no provider abstraction to adopt — this is the one scope where rule one has nothing to apply to. Recommend its own pass behind a `ProviderClient` trait on `reqwest`, not folded into pass 7 (§12.10) |

**And one thing that needs no decision, only writing down:** `/health` and `/ready` are a contract with a shipping desktop app. §6.6 and §7.7 should name them.

### 12.9 The process contract — the other thing the desktop app depends on

`installer/install.sh` is not just how Chalie gets installed, it is how Chalie is *supervised*, and nothing in the plan names that contract:

- **One pidfile, one signal.** `~/.chalie/chalie.pid`; `_is_running()` = `kill -0`; `stop` = `kill -INT`; SIGINT is explicitly chosen because "the backend handles it and shuts its services down cleanly". `run.sh` writes exactly one pid, and the installer polls that file for up to 30 s before declaring success.
- **A deliberate anti-double-start guard.** The stop path refuses to clear the pidfile while the process lives, on the grounds that a stale pidfile "hides a running Chalie and lets the next `start` boot a second one on the same database." That is a **single-writer-on-one-SQLite-file** invariant, stated in a shell script — and it is the same invariant §12.4's thirteen process-global rows and decision 8 keep circling.
- **Default bind is `--host=0.0.0.0`, port `31025`.** The desktop app's `server.rs` and `watcher.rs` both assume that literal address. The Rust side must decide deliberately whether v2 keeps binding all interfaces on a home LAN or narrows to loopback — inheriting it by silence is not a decision.
- **`watcher.rs` self-heals by restarting.** If the install stops answering, the app re-runs the start path. Once the server is a process *set*, "stopped answering" and "partially alive" are different states, and the current code cannot tell them apart.

This is pass-1B-adjacent rather than pass-1B, because `/health` and `/ready` land there and the semantics of "alive" are what the desktop app actually consumes. It should be an acceptance criterion, not an implementation detail discovered in pass 6.

### 12.10 The provider layer — 7,472 lines where rule one does not apply

`~/notes/chalie-port/14-channels-media-providers.md` §3 landed, and it is the one place in the whole port where **"always use the Laravel way" has no answer.** Laravel for Rust has no provider abstraction to adopt. The honest fit is "an HTTP client and a config store", and everything else is ours.

Measured true size — pass 7 currently budgets it one line:

| Group | Files | LOC |
|---|---|---|
| `services/llm_clients/` — 21 platforms + shared base | 28 | **3,519** |
| Contract + DTO (`provider_client` / `provider_api` / `llm_service`) | 3 | 327 |
| Orchestration + telemetry | 6 | 735 |
| Config / admin / probing | 5 | 1,375 |
| HTTP edge (wizard, roles, model lists, test) | 17 | 806 |
| Thinking levels + vision provider | 9 | 710 |
| Credential vault (`vault_service.py`) | 1 | 545 |
| **Total** | **68** | **7,472** — **8,017** with the vault |

That is **11% of the backend** and a **quarter of the "outer edge"**. Six axes genuinely vary per vendor and they *are* the porting cost: four auth shapes (key, host+key, keyless-with-`"EMPTY"`-placeholder, and **no credential at all** — Codex CLI shells out to a binary with its own OAuth store and scrubs `OPENAI_API_KEY` from the child env); three tool-calling wire formats plus one platform that **discards tool calls entirely**; a 274-line thinking-level matrix mapping five internal levels onto nine vendor vocabularies, where **five vendors must spell `LOW` out explicitly because they default to the top of their scale — "silence buys the maximum"**; context-window discovery by probe with no model table anywhere, clamped to 200,000 and persisted to a column that then becomes the only window anything is sized against; five vocabularies for cache-hit telemetry; and an error taxonomy whose key function, `is_token_limit_message`, is a **seven-string prose matcher** with no framework equivalent, because Gemini, Codex and every non-OpenAI host have no machine-readable size code.

Five things worth acting on:

1. **The best native win in this layer is cancellation.** There is **no streaming anywhere** — every send is one blocking round trip, and the UI's typing feel comes from turn-state frames, not tokens. Because calls carry `timeout=None` deliberately, Stop is implemented by tearing the TCP socket down from a watcher thread: `socket_abort.py` (89 lines) keeps a `socket.fromfd()` duplicate across the TLS handshake and calls the *unbound* `socket.shutdown` to dodge a non-thread-safe `SSLSocket.shutdown`. That plus the 16-line poller **disappears** under `reqwest` + `tokio::select!`. Conversely, if the Rust port keeps blocking calls with no timeout, it inherits the whole trick.
2. **Streaming is a new feature, not a port.** Zero `stream=True`, zero chunk callbacks. Anyone who wants token-streaming in v2 should know they are adding it, not preserving it.
3. **Retry is inline, not queued — so queue backoff is not the substitute.** `provider_service.py` says outright "Retry is NOT this layer's job", and both SDKs are built with `max_retries = 0` precisely so nothing re-sends behind Chalie's back. The loop is `_send_with_retry` in the MessageProcessor: **3 attempts, no backoff, no jitter, no sleep**, a user-facing toast between attempts, cancel-check each pass. Size faults take a separate path — catch `ContextLimit`, compact, re-send, bounded. None of that is a queue job; it is intra-turn control flow.
4. **No tokenizer anywhere, on purpose.** The pre-flight gate is reactive: it reads what the *provider itself reported* for the previous call on that channel and withholds at ≥90% of the pinned window, then disarms because compaction makes the reading stale. `tiktoken` was removed deliberately and the boot gate exists to stop it coming back. So v2 needs `tokenizers` only for the local embedding encoder, not for the spine.
5. **Two port-forward hazards found in the drift window, both to settle before any merge forward.** `llm_clients/strata.py` (38 lines) is **new since our base and broken**: imported by nothing, absent from `PROVIDER_CLASSES`, and it imports `STRATA_REASONING_EFFORTS` from `thinking_map.py` — a name that does not exist there, so importing the module raises `ImportError`. Finish or delete it. And `providers.dimensions` is a **dead column** — written, cached, echoed by the API, read by nothing, because embeddings are hard-wired to the local GTE-ModernBERT encoder. Do not carry it into the initial migration unless the "embedding provider" idea is actually returning.

**Local AI, for the same reason:** of the 2,708 lines, roughly **1,100** is model plumbing that maps onto `ort` + `tokenizers` directly. The other **~1,600** is audio DSP, English text normalisation, chunking policy, failure taxonomies and file bookkeeping — hand-written in any framework. RapidOCR is the hard one: a three-model PP-OCR pipeline (det → cls → rec) whose geometry lives inside the Python library, and **there is no maintained Rust equivalent.** Either re-implement the pre/post-processing over raw `ort`, or keep a Python sidecar — which is a desktop-packaging decision, not a backend one. New decision 14.

### 12.11 The frontend verdict: keep the SPA — and a correction to §12.3

`~/notes/chalie-port/11-frontend-vue.md` §7 and §8 landed. It answers decision 10, and it also overturns what I wrote into §12.3 an hour earlier. Both halves below.

**The correction first.** My §12.3 conclusion — "live props are reachable from Vue, with hand-wired glue that Laravel does not document or support" — had the premise right and the conclusion wrong. The premise is exact: `@laravel/echo-vue` and `@inertiajs/vue3` get **zero** hits across all 65 mirrored pages, `@laravel/echo-react` nine, `@inertiajs/react` eighteen, and `inertia.md:709` literally reads "**When using Reverb with React**, install and configure Echo". But that is a **documentation gap in the corpus, not a platform gap**: checked against the npm registry on 3 Dec, `@laravel/echo-vue` 2.6.3 is an official release of the `laravel/echo` monorepo (`packages/vue`, peer dep `vue ^3.0.0`) exporting `configureEcho`, `useEcho`, `useEchoPublic`, `useEchoPresence`; `@inertiajs/vue3` 3.11.0 ships a real `./echo` subpath export with `@laravel/echo-vue ^2.0.0` as an optional peer dep; the upstream Inertia v3 live-props page carries a Vue example next to React and Svelte. So decision 10's blocker **closes**: unproven on v0.1 parity, not unsupported.

**Decision 10 itself: keep the Vue SPA.** Laravel for Rust should be a **JSON API + static asset server + broadcast publisher**, and the three Vite builds stay as they are. The case does not rest on framework support at all — it rests on what the UI is, measured:

- **`RouterLink` / `router-link`: zero hits in the entire frontend.** One `<a href=` in the whole tree, **21 `window.location`** hits across 9 prod files. Inertia's entire value proposition is link-driven navigation with partial reloads, and Chalie has no links.
- `interface` has **no `vue-router` dependency at all** — zero route records, three HTML entries declared in `vite.config.ts`, 42 components / 9,159 LOC, 13 Pinia stores / 2,262 LOC of client state, 114 `computed`, 24 `watch`, 30 `nextTick`. That is a live app, not a page.
- The part Inertia cannot represent: **1,115 LOC of turn state kept as DOM attributes** (`turnDom.ts` 644 + `driftDispatcher.ts` 471) and **74 `data-*=`** sites. Turn patches land under a monotonic ticket so a stale refetch cannot repaint a settled turn. `context_usage` mutates a number, `browser_tabs_changed` mutates a list, and the screencast carries **binary JPEG frames**. None of that is "reload this prop".
- **Document-style surface in the whole product is 3,113 of 23,369 prod `.vue`+`.ts` LOC — 13% — and all 3,113 of it is `brain`.** 27 of 42 interface components (6,875 of 9,159 LOC) touch a store, a timer, a socket or scroll position.
- `shared` (2,381 LOC, no build step, `exports` → `./src/index.ts`) is imported as raw source by both apps **and by `desktop/`**. Two Inertia apps cannot share one raw-source package; `@chalie/shared` would have to be duplicated into two `resources/js/` trees and `pnpm tauri build` would break.

**The one defensible Inertia target is `brain`** — 20 route records, 5 forms, 38 inputs, 5 selects, 7 tables, zero WebSockets: a document-style CRUD app. It would buy typed props, live props replacing the manual reloads behind `useAsyncResource.ts` (5 call sites), and `Authenticate` replacing the `router.ts:88` guard, at the cost of 12 API wrappers / 870 LOC. Honest size: ~4k LOC in its own pass. **Not pass 1B.** Inertia buys auth nothing at all: all three today's gates (`validate_session` redirect, `router.beforeEach`, `signInGate()`) have Laravel twins that work identically against a static `index.html`.

**What pass 1B must actually specify instead — seven things, with the doc lines that make them legal:**

1. **Separate Vite builds, output into `public/`.** `interface/dist` → `public/`, `brain/dist` → `public/brain/` (brain keeps `base: '/brain/'`). **Do not use Laravel's `vite()` helper** — it needs entry points declared in the Vite config, and the default root view is React-shaped (`{{ vite_react_refresh() }}`, `resources/js/app.tsx`, and `inertia.md:71` "New Laravel applications come pre-configured with React…"). Chalie's HTML comes from Vite; the Rust side serves files, it does not render documents.
2. **A fallback per app, not one global fallback.** `lifecycle.md:66` and `routing.md:634-635` confirm Laravel's ordering is *public file first, then fallback route* — which is exactly Flask's current six-static-routes-plus-deliberately-last-SPA-catch-all ordering, reproducible rather than improvised.
3. **`/ws` → Reverb + Echo works from Vue with no binding layer and zero `.vue` changes.** `websockets.md:31` states the escape hatch itself: Reverb speaks the Pusher protocol, so "**any other Pusher-compatible client library** can connect". Add `laravel-echo` + `pusher-js` inside the existing `WebSocketService.ts` (409 LOC). Subscription auth is server-side at `POST /broadcasting/auth`, signed with `REVERB_APP_SECRET`, so Reverb needs no access to sessions or the database. What it buys outright: `pusher-js` reconnect replaces the 1000 ms → ×1.5 → 30,000 ms backoff and the 30 s / 90 s watchdog; named private channels replace the `channel=` routing key (the §12.4 "fix, not port"); **cache channels** replace the `onConnect` catch-up reads for `agents`, `pending` and `asks`; presence channels replace the "is anyone listening" early return.
4. **What it does not buy: the frame vocabulary.** The four-way discrimination (`status` / `state` / `tool_name` / `type`) has to become one typed broadcast event per frame kind — a server change with a client mirror in `driftDispatcher.ts` and the seven WS-adjacent stores. And the refocus repair stays ours: `pusher-js` reconnects, but nothing re-checks liveness when a throttled background tab regains focus.
5. **`/ws/browser/<tab_id>` keeps its own raw Axum upgrade route.** Pusher is channel pub/sub over JSON control frames; binary JPEG out and coalesced input in do not fit, and `websockets.md:248` is blunt that Reverb "runs in a single process, keeps all connections and channel state in memory, and does not scale". Client files stay put.
6. **Do not adopt `@laravel/stream-vue`.** It is the only Vue package in the corpus, and it rides `text/event-stream` — a protocol the backend deleted deliberately and the frontend never used (0 `EventSource`). Adopting it resurrects a dead design.
7. **Static-asset headers are a port requirement, not a detail.** `no-store` on HTML, `immutable` one-year on hashed assets, and the exact catch-all ordering — the desktop app and every browser cache in the field depend on them.

### 12.12 The framework-fit ledger — rule one applies to about 10% of this scope

`~/notes/chalie-port/14-channels-media-providers.md` §4 is the most useful thing in the whole audit, because it grades every subsystem against the docs corpus instead of assuming the framework wins. Verdicts are **ADOPT / PARTIAL / NONE**, with the doc slug and line that proves each.

Of the **10,725 lines** in scope (local AI 2,708 + provider layer 8,017 incl. the vault), the framework has a native surface for roughly **1,000–1,200 — call it 10%.**

**ADOPT — delete the Python:**

| Chalie today | Laravel surface |
|---|---|
| `SocketAbort` (89) + the `provider-stop-<turn>` poller — socket shutdown under TLS | `task::select!` cancels the loser (`tasks.md:44-60`); the whole 105-line abort subsystem becomes a framework feature |
| Subprocess providers: Codex CLI 416, iMessage `osascript` 252, `chrome-headless-shell` | `processes.md` — captures stdio and exit codes, enforces timeouts, kills the child group on cancel, `.timeout()/.idle_timeout()/.forever()`, `stop(grace)`, and `process::fake()` for tests. Near-exact, including the fake |
| Five concurrent vision probes via `ThreadPoolExecutor` | `task::try_join!`, `stream::buffered(limit)` |
| `threading.Thread` for TTS synth, model preload, MCP heartbeat, watchdog | `task::background` (graceful-shutdown aware), `task::spawn_blocking` for CPU work |
| Hand-rolled cron 1,981 LOC + the voice-synthesis retry loop | `#[job(backoff=…, timeout=…, retry_for=…, max_errors=…)]`, `failed_jobs`, the `failed` hook, scheduling, batches — **the single biggest deletion in the port, and the one place the framework is strictly better than the Python** |
| `ProviderCacheService` (182) and class-level TTL dicts | `cache::remember(key, 10.minutes(), …)`, memory/database/redis/failover stores |
| `wrapper_rate_limiter.py` | `Throttle::per_minute(60).bucket(…)`, counters in the cache store |
| 16 provider test files using `monkeypatch`/`MagicMock` across 71 test files | `client::fake()` and `process::fake()` — **fakes at the HTTP and process boundary instead of monkeypatched SDKs.** This is where the port genuinely gets something for free |
| **Nothing** — feature flags do not exist in the backend (zero grep hits) | `#[flag]`, DB-backed per-user state, compile-time name checking. **This is new, and it should be adopted for the migration itself**: ship Rust subsystems behind flags while Python and Rust coexist. There is nothing to port and everything to gate |

**PARTIAL:** HTTP transport (native, but the vendor wire translation and error taxonomy are not) · timeouts (native — but Chalie's current behaviour is deliberately "wait forever", so set it consciously) · retries (see trap a) · typed errors (`errors.md` covers most; `ContextLimit` does not) · the vault (`crypt` keys off `APP_KEY`; Chalie derives from **the user's password** with a wrapped-DEK backup so a reinstall can reopen an existing vault — that stays a hand-written `ring` component; layering `crypt` on top is fine, replacing it is not) · hashed bearer tokens (bcrypt only, wrong cost for high-entropy random tokens) · provider config (models and a settings table — **provider rows are domain data the user edits at runtime, not `config()`**) · broadcast frames (fine for turn events, useless for the browser hand-off).

**NONE — a crate problem, no framework opinion at all:** ONNX inference, zero corpus hits · audio DSP, phoneme and chunk policy, English normalisation, hallucination collapse (~1,600 lines) · OCR · MCP, zero corpus hits, 1,957 lines · Telegram and iMessage as transports (`notifications.md` ships email, SMS, Slack and "custom channels such as Discord"; no Telegram or iMessage driver anywhere, and the long-poll inbound loop has no framework home) · token counting — **and none needed**, keep the reactive provider-reported gate, it beats an estimate · prompt caching, it is a field in a JSON body.

**And one that is NONE for this deployment specifically:** `queries.md:513-547` does ship `db::vector`, `similar_to`, `cosine_distance` — but `:516` states vector queries run on **PostgreSQL with pgvector** and **MariaDB 11.7+**. Chalie is a single-file SQLite app. So the native vector path is unavailable here, which is the same wall §4 hit from the other side. Either keep `sqlite-vec` through a raw-connection escape hatch or change the engine, and changing the engine is a product decision, not a porting one.

**Three traps where the framework actively hurts:**

1. **The HTTP client's retry will double-send completions.** `.retry(3, Backoff::exponential(100.ms))` is a good feature, and `http-client.md:407` warns about it in the docs themselves: *"Retrying resends the same HTTP request. Only retry idempotent operations or requests protected by an idempotency key."* An LLM completion is neither — which is exactly why both Python SDKs are constructed with `max_retries = 0`. **Adopt the client, leave `retry` off for chat sends, put the backoff at the turn level.** That keeps today's semantics and gains `Retry-After` awareness, which Chalie currently has for Telegram only.
2. **Cancellation does not fix local inference.** `tasks.md:216`: *"Once a blocking closure starts running, it cannot be cancelled mid-flight; wrapping its handle in `task::timeout` stops waiting for the output, but the closure itself still runs to completion."* So a `spawn_blocking` embedding or Moonshine run behaves exactly like today's `_stt_lock` + `future.result()`. The provider-abort story gets much better in Rust; **the local-inference abort story does not improve at all.** Say it before someone assumes async fixed it.
3. **Concurrency defaults will OOM the model runtime.** `embedding_service.py:205-238` exists specifically to *serialise* inference — measured 3,482 MiB versus 773 MiB steady state, 500 MB+ per concurrent `session.run()`. Queues and `buffered(limit)` default to "as much as possible". Any port that moves embedding generation onto a normal queue without pinning it to one worker re-introduces a bug that was fixed years ago. Single-worker queue or `Semaphore(1)`, deliberately.

**The expectation this sets, and it contradicts the pitch made on 2 Dec:** for the provider and local-AI layers the Rust line count **will not be dramatically lower.** It will lose the threads and it will become far more testable, but it will not lose the code. The deletions that *are* real are the ones in §2.4 — mypy, the ORM, the home-grown queue — not this layer.

---

### 12.13 Configuration — the plan assumes an env-configured app. Chalie is not one.

From the ops inventory (`~/notes/chalie-port/15-ops-build-crosscutting.md` §2), measured at `cf9fa264`:

| Fact | Number |
|---|---|
| `os.environ` / `os.getenv` call sites in the whole backend | **9**, in 7 files |
| Distinct env vars the app reads | **5** — `CHALIE_ORT_INTRA_THREADS`, `CODEX_BIN`, `CODEX_HOME`, plus `OPENAI_API_KEY` / `PATH` only in tests and `abilities/bash.py` |
| `.env` files in the repo | **0** — and no `python-dotenv` in the 62 pinned deps |
| CLI flags that configure the process | **2** — `--port` (31025), `--host` (0.0.0.0) |
| Keys carried by `runtime_config` | **2** — `port`, `host` |

So §5's "config files replacing runtime_config" replaces **a 15-line dict carrying two values**, and §3's "feature switches → feature flags" has no existing mechanism to replace. Config actually lives in five layers:

1. the two CLI flags, whose defaults are **duplicated in three places** — `run.py:33-34`, `workers/rest_api_worker.py:24-25`, and the `Dockerfile` `CMD`;
2. `runtime_config.py`, a module-level dict with four production call sites;
3. **`backend/configs/` — 25 files, 1,671 lines** of `ProcessorConfig` subclasses (16 channel modules, 1,069 lines over a 227-line base) and 9 enum modules. **This is code and it must stay code.** Porting it into `src/config/` turns 1,671 typed lines into untyped runtime data — Rust consts or a static registry;
4. six DB-backed runtime tables (§12.14);
5. **`file_mapper_service.py` — 293 lines, 39 path helpers, 16 constants, all anchored at `Path(__file__).resolve().parents[2]`**, docstring verbatim: *"Canonical file-system layout for Chalie. Hard-coded, no env overrides."* `data/`, `data/secure/`, `data/models/`, `data/documents/`, the `code_agent_workspace`, `resources/`, the frontend `dist/`, `VERSION` and `credentials.json` are all **inside the install directory**. No profile dir, no XDG/AppData concept, no override.

**That one line is the biggest obstacle to a shipped binary, and it is what actually gates Windows/Linux.** Decision 13 asked whether the other OS targets are v2 or v2.1; the honest answer is that they are a filesystem-layout problem first and an identity problem never. The fix is one `CHALIE_HOME` variable defaulting to a profile directory plus a `src/config/filesystem.rs` replacing the 39 classmethods — a **redesign, not a port**, and it needs its own line in the ladder.

Three traps in the config path:

- **There is no config cache to invalidate today.** Every `Setting.get_value` is a fresh SELECT, memo nowhere. A Rust config layer that resolves values at boot **silently changes behaviour**: `Setting.get_bool(SSL_ENABLED)` currently reflects a change made seconds ago, while `_deployment_origins()` deliberately does *not* — resolved once at app construction, which is exactly why `PUT /api/system/network` ends in `request_restart()`.
- **`settings.value_type` is decorative.** A label nothing enforces: 7 of the 10 live rows are `string`, including `voice_enabled` and `thinking_level_override`, which are semantically boolean and enum. **There is no machine-readable definition of the settings surface anywhere in the repo**, so a typed Rust config struct must re-derive the 10 live keys by hand — that table is a pass-1A deliverable, not an afterthought.
- **The vault's KDF parameters must be constants, never env.** `vault_service.py` (545 lines) pins `pbkdf2_sha256`, 600,000 iterations, 12-byte nonce, 32-byte DEK, `0o700`/`0o400` modes, retention 6. A wrong iteration count arriving from an env var **silently invalidates every existing vault**. Measured drift while verifying: **27** `vault_backup_*.json` files in the live install against a retention of 6 — pruning only fires on a DEK write, so the ceiling has not been holding across upgrades.

**Absorb** (all clean): the two CLI flags → `Env` plus the server's own listen config; `contracts/constants/auth.py` (4 constants — cookie name, 30-day TTL, `auth_session:` prefix, 10-per-60s login limit) → `src/config/session.rs` + `rate_limit::attempt("login", …)`; the three hand-rolled security headers → `SecurityHeaders`; `MAX_CONTENT_LENGTH = 50 MB` → request limits; `ProxyFix` → `TrustProxies`/`TrustHosts`; the worker/scheduler registration → `#[schedule::tasks]` + `queue:work`.

**Keep** (domain state, not configuration — Laravel must not absorb these into `src/config/`): `settings`, `tool_configs` (26 rows / 5 namespaces live, 18 of them vault-sealed blobs, **no sensitivity column — encryption is a per-caller convention, unlike `settings` where it is a column**), `providers`, `mcp_client_servers`, `policy` (493 rows live, 5 channels × 131 permissions, seeded idempotently from a 20,516-byte JSON asset), `vault_config`/`vault_secrets`.

Genuinely ambiguous: `deployment_domain` and `ssl_enabled` are DB rows only so the System page can change them and restart. In Laravel, CORS and TLS are config and middleware concerns. → **decision 17.**

### 12.14 Identity — one account, zero user columns, and a desktop/TLS contradiction

Measured at the baseline: `grep -in 'user_id|owner_id|account_id|tenant' backend/schema.sql` → **0 hits**, across **37** `CREATE TABLE` statements (46 objects with the 9 virtual, 42 indexes, **0 triggers**). Not one row in the whole database is attributable to a person.

Three assertions, in the order that constrains us:

1. **`vault_config (id INTEGER PRIMARY KEY CHECK (id = 1))`** — the clearest single-instance assertion in the schema. The entire database is encrypted under one DEK derived from one password, so it **cannot** hold two people's separate secrets.
2. **`master_account`** — exactly one login per install, and the table is named for it; `POST /api/auth/register` counts the table and 409s "Master account already exists". **There is no password-change, password-reset or account-delete endpoint anywhere** (`change_password|reset_password|forgot_password` → 0 production hits). Rotating the master password today means raw SQL plus a re-sealed vault. Decision 2 ("promote it to `users`") therefore costs far more than a rename: Laravel's whole reset/verification surface assumes a per-user credential that can rotate, and today **the credential *is* the vault key**.
3. **`auth_sessions (token TEXT PRIMARY KEY, …)` identifies nobody.** The hot store key is `auth_session:<raw token>` = `"1"`; the durable row keeps only the SHA-256, keyed differently from the hot store. So even after adding a `users` table, **nothing could authenticate to one**. Bearer wrapper tokens are equally unbound — "opaque bearer credentials" per migration 003, and migration 021 dropped the inbound MCP bearer token outright.

Also absent, and this is the fact the desktop story hinges on: **no install id, instance id, device id, licence, pairing code or control-plane registration anywhere.** A grep for five identifier names returns 3 lines, none of them an identifier. Nothing in the product can record *"this desktop app is paired with that instance"* — which is precisely why `config.rs` holds the **plaintext master password**: it is not sloppiness, it is the only credential that opens the vault. A keychain-held wrapper token becomes possible only when the vault design changes. **→ decision 19.**

Three surfaces to fix in the port rather than inherit:

- **The MCP listener is unauthenticated on `0.0.0.0:8462`**, and `McpListener.reconcile()` re-reads enabled/port from the DB every 5 s — so it can open **without a restart**, on a default LAN-exposed install. Laravel terms: a bind-address default plus a listener token. Neither exists today.
- **`ProxyFix(x_host=1)` with no host allowlist**, on a `0.0.0.0` default, with **zero trusted-host validation anywhere** (`SERVER_NAME|trusted_hosts|allowed_hosts` → 0). Laravel ships `TrustHosts` **on in production**, so this is free — but it is also a behavioural change: it 400s unknown `Host` headers, which will break a LAN install reached by IP unless the allowlist is written deliberately.
- **`credentials.json` must not ship.** `try_login()` reads a plaintext password from the install root, and `_preflight_login` runs it on **every request whose vault is locked or which carries no user**, with the authenticating request itself honoured downstream. Documented dev-only and gitignored, but it is an auto-login door inside the request pipeline.

**Fail-open TLS.** `_resolve_ssl_context()` on any cert failure **writes `ssl_enabled = false` back to the DB** and serves plain HTTP rather than crash-looping. Keep that (a laptop that survives a bad cert) or crash loudly — decide, don't inherit.

**And the contradiction nobody had written down: desktop and TLS are mutually exclusive today.** `session.rs::hand_over_session` rewrites the server's own `Set-Cookie` onto the canonical host and **refuses a `Secure` cookie** (`session.rs:79-90`) because the window is `http://localhost:31025` — while the server sets `secure = Setting.get_bool(SSL_ENABLED)` on every session cookie. Turning `ssl_enabled` on **locks the desktop app out**. Any v2 shipping both needs TLS on loopback with a trusted cert, or a different cookie story. This is a new acceptance criterion on decision 7.

Corrections and additions to §12.2, verified directly rather than copied: `src-tauri` is **2,087 lines of Rust** across 11 `.rs` files (the ops inventory printed 1,884 against a shorter file list; §12.2's 2,090 is right). Three facts it missed — the watcher **starts the instance itself** when the server is unreachable *and* mode is local *and* `~/.chalie/app` + `~/.local/bin/chalie` both exist; `windows.rs::classify` admits exactly **four** origin verdicts and refuses everything else, with `"csp": null` in `tauri.conf.json`; and `ServerStatus { has_master_account, vault_state, has_session }` is the instance's self-description, with a comment stating `has_session` is the only honest signal *"because a Chalie keeps its vault key in memory, so a restart locks the vault and signs everybody out while leaving their cookies valid for weeks."* The desktop's whole keep-alive is a **15-second poll with a 60-second rate-limit backoff** — two app instances is a self-inflicted lockout, which §12.2 already notes.

**Do not resurrect `api_key`.** `Setting.get_api_key_or_generate()` mints a token into the `api_key` row at boot, vault-sealed, and **nothing reads it as a credential** — its own stored description, "REST API authentication key (auto-generated on startup)", is false. Wiring it up as a Laravel API key without binding it to a principal invents an auth path the product never had.

One correction to an earlier section of this plan: §12.4's worker count. `_register_workers` registers **7** named threads, not 6 — `file-index-service` (`run.py:344-345`) was missed, and four of the seven go through `_try_register`. Related: `workers/rest_api_worker.py` (35 lines) is a **second, parallel** entry point with its own duplicated `0.0.0.0`/`31025` defaults and **no TLS resolution at all** — the worker `run.py` actually registers is `_flask_worker`, inline at `run.py:355-366`. Anything started through the standalone module silently loses TLS. A Rust port inherits that as "two ways to start the server" unless it is deliberately deleted.

### 12.15 The database-file model — the largest correction to pass 1A

§6.5 asserts the per-release database model "still goes away" and that rollback becomes "copy the file aside, migrate in place, restore on failure". Having now read `backend/services/versioned_database_service.py` — **728 lines** — that is understated by an order of magnitude, and there is a better option on the table than the one the plan implies.

What is actually there, from its docstring and code:

- **One `.sqlite` file per release**: `data/chalie-<version>.sqlite`. On the first boot of a new build the file is built from `schema.sql`, then the previous release's rows are copied forward **table by table**. Verbatim: *"An existing file is never touched again: no ALTER, no DROP, no in-place DDL of any kind."*
- **The copy is deliberately not one transaction.** Each table is a single autocommit INSERT-SELECT, so a table SQLite cannot read costs only itself — logged, and named in the `database_lineage` row. The alternative, converging the live file in place inside one `BEGIN IMMEDIATE`, **shipped in 1.3.0 and was reverted** because it "turned one damaged table into a poisoned transaction and a boot that could not complete."
- **Virtual tables are carried by module**: `vec0` rows copy directly, `fts5` indexes are **rebuilt** from their content table (every FTS5 table in the schema is external-content), and shadow tables are excluded because "writing to one behind its module's back corrupts the index it belongs to". `sqlite_sequence` is carried forward so ids continue.
- **Retention is 3 files — a two-release downgrade window.** The file just provisioned is never pruned, because "a downgrade would otherwise delete the database it is about to open." A target file with no lineage row is renamed `<name>.incomplete-<timestamp>` rather than deleted, with a name deliberately not ending in `.sqlite` so the source scan cannot mistake it for a release database.
- Two carries are **stop-on-failure, not skip**: `compactions` rebuilt onto transcript row ids, and thread rows synthesised for pre-thread sources — *"those rows are the conversation's checkpoints, and losing them silently would change what the person's conversation shows."*
- Fixed boot order: snapshot restore, then `provision()` **before the first `Database.conn()`** — nothing may open the main database ahead of it. WAL sidecars are removed with their file, because a stale `-wal` beside a recreated file replays the dead database's frames onto the new one.

**Why this changes pass 1A: Chalie already performs no DDL at upgrade.** There is no ALTER-at-boot story to delete. Laravel migrations run from an empty file produce exactly what `schema.sql` produces today, so the two models are more compatible than §6.5 assumed.

| | Schema source of truth | Upgrade | Rollback | Dies |
|---|---|---|---|---|
| **A — Laravel's model** | ordered migrations, one long-lived file | `migrate` in place, forward-only | hand-written file copy, must be built and tested | `versioned_database_service.py` (728), `schema.sql`, `migrations/runner.py`, `database_lineage` |
| **B — hybrid** | ordered migrations | provision a **new** file per release by migrating an empty file, run a slimmed copy-forward, swap | **free** — the 3-file window already exists | `schema.sql`, `runner.py`; the service shrinks to the carry |
| **C — status quo** | `schema.sql` snapshot | copy-forward | free | nothing in v2 |

**B is the shape that satisfies rule one without a resilience regression.** Laravel owns *what the shape is* — the §6.2 initial migration becomes the single schema truth instead of `schema.sql`; the surviving half of the service owns *carrying rows between files*, which Laravel has no equivalent for and never will. It needs one thing Laravel does not do by default: pointing `migrate` at a database path that is not the live one — just `DB_DATABASE` in the environment for a provisioning step. It also makes **spike A mandatory twice**: the FTS5 and `vec0` DDL must be creatable inside a Laravel migration *and* on a file that is then ATTACHed by another connection.

What A buys over B is one fewer concept and no table-intersection semantics ("no column in common with the source, skipped" is a real code path). What A costs is the corrupt-table isolation learned the hard way in 1.3.0, and two releases of downgrade that exist today and would have to be re-invented. → **decision 18.**

Two traps either way:

- **Do not port the 26 ledger steps.** They are one-off backfills against shapes already baked into `schema.sql`, so against a fresh Laravel database they are no-ops at best and destructive at worst: `migration_007_scheduler_cron` **deletes every `scheduled_items` row unconditionally**, and `migration_008` re-fires on a v1→v2 ledger-key bump with a legacy sentinel gate. The initial migration is `schema.sql`'s shape, full stop; the ledger history is Python's.
- **`runner.py` is a compat layer for a scheme v2 will not have.** It refuses to run anything when the ledger table is missing ("provisioning has not run … skipping all startup migrations"), and `_LEGACY_STEMS` exists purely so a bumped ledger key still honours an older boot wrapper's sentinel. Delete the whole thing; do not translate it.

### 12.16 The turn loop — 11,035 lines, and the honest answer is rewrite

Source: `notes/chalie-port/13b-agent-runtime-core.md` (in progress; §1 complete, delegation / scheduling / memory / MCP still being written). This closes the "Pending" note at the end of §12.5 for the loop itself.

Measured as one subsystem: **55 files, 11,035 lines** — `message_processor.py` plus the 15 services it drives, 28 provider clients, 10 row models, `consumer.py`, the exception types.

**There is no framework substitute for any of it.** The docs' `#[workflow]` is a deterministic-replay durability model; an act loop is an interactive, live-streaming, user-cancellable computation whose latency budget is seconds. Pass 7 is a **rewrite in Rust idiom**, not a translation, and it is the largest single rewrite in the port. Against Dylan's "we'll essentially just do a bunch of boilerplate" expectation, this scope is the exception that must be named: it is the one place where the port is *harder* than the Python it replaces, because 1,627 lines of control flow held together by nine mutually-back-referencing service objects have to be re-shaped before they can be re-written.

Things that must be decided, not ported:

- **The service mesh.** `__init__` builds nine coordinating services, each holding a back-reference to the processor (`_common` rule 3: "each holds this mp"; rule 4: they reach one another only through `self.mp.<service>`). **Zero are injectable from outside.** Rust has to choose between `Rc<RefCell<…>>` interior wiring and a `TurnContext` struct passed into every service. The Python docstring says the mesh is *why the file cannot be split further* — so this is the seam the Rust design gets to pick, and it is where testability is either won or lost.
- **Thread-per-turn → task-per-turn.** `_start()` spawns one OS thread per turn; across the backend there are **31 `Thread(` sites and 13 `ThreadPoolExecutor` sites** — threads are the entire concurrency model. Maps onto `task::spawn` / `background`. The recursion in `_step()` (`return self._step()`, line 944) must become a `loop`: there is **no iteration cap and the code says so**, so a deep turn is a stack-overflow risk in Rust that does not exist in Python. Close it by iterating explicitly.
- **`_waiters: dict[int, _Waiter]` (line 245) is process-global, in-memory, and has no DB representation.** It is shared between `deliver()` and `_drain_lane()`, and it is what makes the `wait=True` delegate path work. **This is the single point where "move turns onto a queue" and "the caller blocks for the answer" collide.** A Rust port that queues turns silently loses every `wait_for` caller. Direct input to decision 8 — see the amendment in §10.1.
- **Post-commit frame deferral has no equivalent at all.** `_held` is a per-thread `(thread_ident, Vec<emit>)`; `_send()` appends instead of emitting while a transaction is open, `_atomic()` drains it only after commit and drops it on rollback. Three sites, all outside tests. Rationale in the source: "a surface told to refetch mid-transaction would read the state from before it." **This is the most easily-lost correctness property in the whole subsystem** — a Rust port that emits inside the transaction re-introduces the exact refetch-before-commit bug the design removes. Needs an owner and an acceptance criterion in pass 7.
- **Cancel is a DB flag, not a signal, and it fails open.** `should_stop()` is a single-row PK read of `cancel_requested`, polled at **17 sites**; a missing row or read error never stops a turn. The checkpoint in `_send_fitting` *after* the response lands and *before* it is stored is what makes a late-arriving cancel count.
- **`finish()` is a conditional UPDATE, not a save.** `UPDATE turn_executions SET … WHERE id = ? AND ended_at IS NULL`, and `rowcount == 0` means the cancel won and is authoritative. **An ORM `save()` would break this** — that is the concrete case where the §2.4 "the custom ORM dies completely" win must not be applied blindly.
- **Turn ids are per-channel `MAX(turn_id)+1`,** and the source is explicit that "atomicity is the single-writer `BEGIN IMMEDIATE` transaction, not a Python lock." Another single-writer-on-one-SQLite-file invariant — decision 8 again.
- **`turn_executions` is a textbook `#[model]`:** CHECK'd four-state machine (`working`/`completed`/`cancelled`/`crashed`) deliberately **separate** from `cancel_requested` — a cancel after a crash leaves `state='crashed'` with `cancel_requested=1` — plus the partial index `WHERE ended_at IS NULL` that serves both the cancel lookup and the boot sweep. `sweep_orphaned()` stamps rows a killed process left open as CRASHED. Port verbatim.
- **The five numeric bounds survive verbatim** — `_MAX_PROVIDER_ATTEMPTS=3`, `_RUNAWAY_TOOL_CALL_LIMIT=5`, `_RUNAWAY_TEXT_LIMIT=3`, `_EMPTY_COMPLETION_STEER_LIMIT=2`, `_CONTEXT_LIMIT_RECOVERY_LIMIT=3`. They are tuned against real model failures, not safety margins. The runaway tally keys on canonicalised `(name, params)` — the same key healing the authorisation gate uses, so both guards share one notion of "the same call". Preserve the sharing.
- **`ContextLimit.recover()` cannot be a `?`-propagated error.** It is a retry-with-side-effects handler that returns control to the loop: write the hand-over, dispatch the compactor, deliberately *do not resend*. Port as a `Result` arm, keeping the `suppress_history ⇒ re-raise immediately` short-circuit, or a channel with no history burns three compactions on a byte-identical request.
- **The prompt is append-only and cache-shaped on purpose:** `cache_prefix=True`, one opening user message, then append-only until a compaction rewrites history. The comment is explicit that re-rendering the prompt would make the provider re-read it from scratch at every step. **This is a cost property, not a style choice** — breaking it silently raises provider spend.
- **Compaction lives in its own table so a compaction never moves a `turn_id`,** and the MAIN watermark is clamped below the in-flight turn's first row so a compaction cannot fold the turn that is running. Keep the table split; do not fold it into `transcript`.
- **The wire gate is one function.** `broadcast_as()` decides, in one place, that an internal channel — memory step, compaction, hand-over, gist — never reaches the browser. That is §12.4's "gate that keeps internal delegate turns off the wire", and it now has a file and line range: `message_processor.py:393-413`, plus the narrower seeding silence at `tool_call_service.py:246-270`.

One stale string to fix rather than port: `_delegate.py:197` tells callers a delegate "exhausted its iteration budget". There is no iteration budget.

### 12.17 The test harness — 42,013 lines to port, and not one machine-enforced gate

Source: `notes/chalie-port/15-ops-build-crosscutting.md` §4 (the ops audit died after §4, so §12.17 is the plan's record of what it did land). Measured at the base `cf9fa264`, via `git archive` — not from the dirty local tree, which is 42 commits older and carries ~10k more test lines.

**This is the assumption the whole ladder rests on, and it is false.** §8's pass table has a "Done when" column that implies there is something green to be done-when against. There is not.

**Size, measured at base:**

| | |
|---|---|
| First-party Python (excl. `tests/`) | **545 files / 70,348 LOC** |
| Test files / defs / classes | **211 / 821 / 299** |
| Test LOC | **42,013** in test files, **43,849** for the whole `backend/tests` tree |
| Ratio | tests are **59.7 %** of first-party LOC — the suite is 60 % of the product |
| Shared harness | **1,836 LOC** — `conftest.py` 431, `_delegates.py` 542, `_browser_live.py` 424, `helpers.py` 238, `_registry_invariants.py` 114, `_tool_result_harness.py` 66, `restx_test_app.py` 21 |
| Fixtures / mock sites / parametrisations | **119** `@pytest.fixture`, **274** patch+monkeypatch, **69** parametrize, **0** xfail |

**The gate is not the test suite — there is no CI test gate at all.** Four workflow files, 236 lines total, identical at base and now: `install-verify.yml` (99, **post-merge push to `main`**, 10-row Linux matrix plus one macOS row), `docker-publish.yml` (39, on tag), `desktop-publish.yml` (64, on release), `codeql.yml` (34, Monday cron). **Zero pytest jobs, zero mypy jobs, zero vitest, zero Playwright, zero Sonar.** `sonar-project.properties` points at `backend/coverage.xml`, which is never produced and does not exist.

So the unit suite is a prose convention: `docs/CONTRIBUTING.md:48` says `pytest -m unit -q` "must pass before any merge — no exceptions", and `:45` promises "three markers, three jobs". **There are zero jobs.** Worse, `backend/pytest.ini` sets `addopts = -x --strict-markers`, so a bare `pytest` **stops at the first failure** — even the local habit cannot see the whole suite in one run. Tiering is by marker, not directory: 172 of 211 files set `pytestmark` at module level (156 unit, 10 e2e, 6 integration), and `tests/unit/` and `tests/integration/` each contain exactly one file. Net **≈808 unit / 36 e2e / 6 integration**. `CLAUDE.md:7` records the real three tiers — unit here, **nightly scenarios in a separate `chalie-nightly-test` repo**, and benchmarks in that repo too. Neither exists in this tree and neither runs in CI.

**The one enforced gate is the one Rust deletes.** The type check runs *as a test*: `tests/test_static_typing_gate.py` (4 functions) shells `mypy` over a hand-maintained `_PACKAGES` roster, and the fourth function reddens the suite if a package exists on disk but is missing from that roster. That coverage-completeness check has **no Rust analogue needed** — a cargo workspace cannot forget a package. This is the cleanest deletion in §2.4(a), and it is also the reason "we drop mypy" must not be read as "we drop the gate".

**What ports cleanly, and it's more than expected.** `conftest.py`'s strategy is already Laravel's: build a golden template DB, then copy it per test. That is exactly the framework's numbered per-test database copies. Two details to keep verbatim: the **random-DEK autouse fixture** — 600,000 PBKDF2 iterations × 821 tests is minutes of pure wait — and the `_quiesce_*` fixtures, which become "do not register `#[schedule::tasks]` in the test profile". The `@pytest.mark.parametrize` sites map to `rstest`/`test_case`. Frontend tests (42 vitest specs / 12,630 LOC, 13 Playwright specs that **throw unless `CHALIE_BASE_URL` points at a running instance**, zero tests in `packages/shared`) belong to the Vue workstream, not this one.

**What has to be authored, not translated.** Four things:

- **The Rust gate itself** — `cargo fmt --check`, `clippy -- -D warnings`, `cargo test`, `cargo llvm-cov`, plus the workflow files to run them. Nothing in this repo runs an equivalent today, so there is no pipeline to port, only one to write.
- **A Rust install-verify matrix.** Today's is 10 Linux rows plus macOS, asserting five things against a real install: `/ready` green, the interface served, **Chromium driving a live page**, a **Kokoro → Moonshine voice round trip**, and **Deno executing a script**. Those assertions depend on 38 Python wheels, three ONNX model sets and a Deno runtime. The Rust version has to assert the same five against a compiled binary — and there is currently **no Windows or Linux desktop row at all**, despite decision 13.
- **Tests that do not exist.** There is no test of the scheduler, the watchdog or the cognition jobs to translate. Pass 5's "a scheduled prompt fires on time" is a test we invent.
- **The harness invariants themselves.** `tests/_registry_invariants.py` and `tests/_tool_result_harness.py` encode checks the framework will not give us for free — ability-roster validity and the tool-result shape across all 55 tools. They must land as Rust boot assertions or `#[test]`s, or the port loses two guarantees it currently has.

**The number that sizes the work.** **119 of the 274 mock sites patch module-level mutable state** — `_vault_state`, `TelemetryService._cache`, `McpClientService._connected`, `FileMapperService._SECURE_DIR`. Each one is a global that must become an injectable dependency before its test can be ported at all. **119 is the testability debt of the port**, and it lines up exactly with the 13 process-global rows in §12.4 and the `_waiters` finding in §12.16. Fix the globals once and 119 tests port as a side effect; ignore them and the suite has to be rewritten from scratch.

**The SQLite cost of decision 1, restated with a number.** The framework's parallel per-test numbered databases work on PostgreSQL and MySQL only. On SQLite every test shares one never-committed transaction, so the suite runs **serially**. 821 tests against 42,013 lines of assertions, single-threaded, with a real SQLite file per test — that is the wall-clock bill for option B, and it should be measured in pass 2, not guessed at.

**Where this work belongs.** Unowned today. Recommendation: the minimum gate — `fmt`, `clippy -D warnings`, `cargo test` — ships **with the first commit under `rust/`**, because pass 2 (models) and pass 1A (migrations) both need `cargo test` to mean anything. The install-verify matrix ships with pass 10, when there is a binary to verify. Treat the 119-globals list as a work item feeding every pass rather than a pass of its own.

---

### 12.18 The sidecar mechanics — verified upstream, and the fork is the wrong fork

Answered against the upstream Tauri v2 docs, the `tauri-plugin-shell` v2 source, Apple's hardened-runtime docs and two Tauri issues. This closes the *mechanical* half of decision 7. What remains is decision 8.

**Declaring it.** `bundle.externalBin` in `src-tauri/tauri.conf.json`, a list of paths resolved against `src-tauri/`. The bundler needs one file per architecture with the target triple as a suffix — `my-sidecar-aarch64-apple-darwin` on Apple Silicon — from `rustc --print host-tuple`. At runtime the plugin resolves it relative to `current_exe()`, so on macOS it lands at `<App>.app/Contents/MacOS/<sidecar>`. One binary, several subcommands: Laravel for Rust is a single executable whose own docs run `cd /app && ./app schedule:run`, so a desktop install is **one `externalBin` and two or three processes of it**. Mechanically Tauri handles that; nothing caps concurrent instances of the same sidecar, and each `.spawn()` yields a fresh `CommandChild`.

**The permission that does not exist yet.** `desktop/src-tauri/capabilities/default.json` is `core:default` and **nothing else**. Today the installer works because `install.rs` calls `tokio::process::Command` directly, not the Tauri shell plugin. A real `Command::sidecar` needs `tauri-plugin-shell` added, and the plugin's default permission set is `allow-open` only — so `shell:allow-execute` and/or `shell:allow-spawn` must be added as scoped entries naming the binary, with an args validator. There is no `$RESOURCE/...` path scope for sidecars in v2; scope entries are command descriptors. A few lines of JSON — but currently zero lines of JSON.

**Signing is where decision 12 stops being optional.** Sidecars are nested code, so the bundler codesigns the sidecar, then the main binary, then the `.app`, and notarisation covers the whole bundle — the updater artifact is the entire `.app.tar.gz`, so **there is no separate sidecar update channel**. But a sidecar that `dlopen`s a SQLite extension `.dylib` fails macOS **library validation** under `hardenedRuntime: true` unless that `.dylib` carries the same Team ID, or `com.apple.security.cs.disable-library-validation` is supplied via `bundle.macOS.entitlements`. Today `signingIdentity` is `"-"` (ad-hoc) and hardening is off, which is precisely *why* a dlopening sidecar would currently run — and ad-hoc signing means notarisation is impossible at all, so users keep having to right-click ▸ Open. **Decision 6 (does `vec0` load) and decision 12 (Developer ID + entitlements) are the same decision on a shipped Mac.** Spike 0a should be run *inside a signed bundle* before decision 12 is answered, not after.

**Supervision has a real API now.** `Command` exposes `set_process_group(bool)` — killing then signals the whole POSIX process group, which is exactly the server-plus-worker-plus-Reverb case — and `kill_on_drop(bool)`, which **defaults to false**, so a dropped handle leaves the process running. `CommandEvent::Terminated` is the restart-on-crash hook `watcher.rs` currently fakes by polling `/health`. Pattern: keep the `CommandChild` in managed state, `set_process_group(true)` plus `kill_on_drop(true)`, restart with backoff on `Terminated`, kill explicitly on `RunEvent::Exit` so nothing is orphaned.

**Two things that are free, one that is not.** A sidecar is an ordinary OS child at the user's privilege level, so writing `~/.chalie` is not restricted by Tauri — the only confinement would be App Sandbox, which is not enabled. The webview talking to it needs that origin in `app.security.csp` `connect-src`, and mixed content (`tauri.localhost` over https calling `http://`) is blocked by the WebView itself, so **prefer an ephemeral port reported by the sidecar** over the hardcoded `31025`. The not-free part: those rules mean the desktop/TLS contradiction in §12.14 bites twice — once in the cookie, once in the webview.

**Net on decision 7.** The sidecar is buildable. The real fork is not "sidecar or installer" but "single process or a process set", which is decision 8 — and under decision 1's single-file SQLite plus the anti-double-start invariant in §12.9, a process set needs a process *group*, not a pid.

### 12.19 The virtual-table map — and four of the companions are dead weight

The question under test: does the SQLite search decision hold? Answer, measured at `cf9fa264` by reading the read and write sites myself rather than trusting the audit: **it holds, and it is cheaper than assumed, because the surface actually exercised in production is a fraction of what is declared.**

My original count stands and is confirmed. `backend/schema.sql` declares exactly **3 FTS5 tables** (`episodes_fts:52`, `data_graph_fts:722`, `memory_graph_fts:746`) and **6 `vec0` tables** (`episodes_vec:309`, `scheduled_items_vec:311`, `lists_vec:312`, `data_graph_key_vec:728`, `data_graph_value_vec:729`, `memory_map_cues_vec:771`). Two more live **outside** the main schema and must not be swept into the initial migration: `file_index_fts` in `data/file_index.sqlite`, created at runtime by `services/file_index_service.py:27-35`, and `example_embeddings` in the search-tool provider asset db, which is a **build artefact** — `utils/generate_search_cache.py:40` drops and recreates it every run.

**The read map, per table, verified by hand:**

| Companion | Read in production? | Site |
|---|---|---|
| `memory_graph_fts` | **yes** | `models/memory_graph.py:161` — `WHERE memory_graph_fts MATCH ?` |
| `data_graph_fts` | **yes** | `models/data_graph.py:208` — `MATCH ? AND d.kind = ?` |
| `file_index_fts` | **yes** | `services/file_index_service.py:117` |
| `episodes_fts` | **no** | zero. Only `migrations/migration_013_rebuild_episodes_fts.py` and one test |
| `memory_map_cues_vec` | **yes** | `models/memory_map.py:194` — `v.embedding MATCH ? AND k = ?` |
| `scheduled_items_vec` | **yes** | `models/scheduled_item.py:140` |
| `data_graph_key_vec`, `data_graph_value_vec` | **yes, generically** | registered as `VecLane`s at `contracts/search_config.py:74-75`, read by the expander rather than by name |
| `lists_vec` | **write-only** | `models/list.py:151` `vec0_upsert`. No read site anywhere |
| `episodes_vec` | **no** | zero reads **and zero writes** in production |

Four vector lanes live, one vector table written and never read, one vector table and one FTS table entirely dead. And the thing that looks like an FTS search is not one: the `episodes.gist` filter at `models/transcript.py:521` is a correlated `threads.summary LIKE ?` subquery, `_GIST_MATCH`, not a `MATCH`.

**Three structural facts a Rust migration must reproduce exactly.**

1. **No triggers.** `grep -c 'CREATE TRIGGER' backend/schema.sql` returns **zero**. The three `content=` tables are external-content FTS5 — SQLite stores only postings plus shadow tables, so every `MATCH` must be joined back to the source by `rowid`, and deletes must be issued as the FTS5 `'delete'` command *with the old column values*. Sync is therefore **application code, not schema**. Laravel's native `full_text` is a Postgres/MySQL feature, so rule one cannot help here — this stays ours.
2. **`indexed_at` is the only sync cursor,** on `episodes` and `data_graph`, and the expander's self-heal invariant is `indexed_at IS NULL AND deleted_at IS NULL` — verbatim at `migrations/migration_019_search_indexed_at_backfill.py:37-38`. `migration_009:18` names the failure mode: rows can exist with no FTS postings and no vector lane, and the system notices through that column. A Rust port that writes row and embeddings together without maintaining that flag silently loses the self-heal.
3. **`rowid` is a join key no column carries.** `episodes.id` is `TEXT PRIMARY KEY` (`schema.sql:15-16`), so both its companions bind to the *implicit* integer rowid, which is not stable across a copy. `services/versioned_database_service.py:193-195` says so outright: "The implicit rowid, named explicitly in every copy: it is the join key between a content table and its vec0/FTS5 sidecars, and no declared column carries it on a TEXT-keyed table." That is what §12.15's carry service must defend in Rust, and there is already a regression test for it.

**What this changes.**

- **Spike 0a shrinks.** It must prove `vec0` for four live lanes plus one write path — not six tables and everything behind them. Same risk, smaller spike.
- **Decision 20, new: do we port `episodes_fts` and `episodes_vec` at all, or delete them in v2?** Both are maintained — a migration rebuilds one, a backfill stamps the other's cursor — and neither is ever read. Given skills were deleted ten hours before our baseline (§12.6), they are strong candidates for vestigial leftovers of that subsystem. If confirmed dead, pass 8 loses a table pair and the initial migration loses two `CREATE VIRTUAL TABLE` statements. Needs a decision, not an assumption: "nobody reads it today" is not the same as "nothing will read it".
- **`lists_vec` gets the same question:** an embedding generated on every list create and rename, never searched. Either it feeds something not yet found, or it is paying per-write cost for nothing.

*Completed since. `~/notes/chalie-port/17-memory-brain.md` finished at 51 KB / 379 lines, covering the write path companion by companion, the index-sync and self-heal contract, and the extension-loading failure mode — all in §12.23. Its §1.2 count of 7 `vec0` and 4 FTS5 tables reconciles with the paragraph above: same objects, different denominators.*

### 12.20 The frontend audit checked itself, and six numbers were wrong

The frontend audit re-measured its own earlier sections and found several figures did not reproduce. Worth recording, because three of the corrections make the port **easier** than this plan currently claims.

| Claim | Measured |
|---|---|
| 74 `data-*` sites across 18 files | 41 assignments in 15 prod files (131 tokens across 23) |
| 27 of 42 components, 6,875 LOC | 26 of 42, 6,766 |
| 70 distinct `/api/` literals | 68 in 22 files, 74 call sites in 21 files |
| 16 `localStorage` in 9 files | 12 in 5 prod files |
| 4 `AbortController` uses in 3 files | 3 in 2 — and **zero in `ApiClient.ts`** |
| 12 `v-show` in `App.vue` | 2 |

**One gap I asserted is false and is now struck.** §12.3 claimed moving built assets to `public/build/` would break the browser test fixtures. It would not: those specs never read `dist/`. They run `vite build({ write: false })` and `route.fulfill` the in-memory bundle. What actually breaks them is `base`, `root` and `configFile` — `refocusReconnect.browser.spec.ts:25-26`, `signInGate.browser.spec.ts:26,46,90,125`. Path correction too: both specs live in `frontend/apps/<app>/src/`, not `apps/brain/tests/`.

**Three gaps the audit had missed, added as 15–17:**

- **15 — the browser specs are a second, undocumented asset server.** They are currently the only automated proof of the static-file fallback ordering. Whoever takes over asset serving in Rust inherits fixtures that simulate a server, and nothing in the plan says so.
- **16 — `/login/` and `/on-boarding/` are routes, not paths.** They 301 from `backend/api/__init__.py:247,255`. Ownership is unspecced, and Laravel's `web` group would redirect them by default.
- **17 — decision 3 rewrites the whole client test corpus.** 60 interface specs / 15,494 LOC and 6 brain / 388 encode the `{success, result, pagination}` envelope and assert the gate asked for exactly `['/api/auth/status']`. "Go RESTful now" is not backend-only: it is a 16,000-line frontend test change, and it is the strongest argument yet for keeping the legacy envelope until the frontend moves in one deliberate pass rather than two.

**Verified upstream, so decision 10 is safe to lock:** `@laravel/echo-vue` 2.6.3 (peer `vue ^3.0.0`, exports only `.`), `@inertiajs/vue3` 3.11.0 with a real `./echo` subpath and `@laravel/echo-vue ^2.0.0` as peer, `pusher-js` 8.6.0, `@laravel/stream-vue` 0.3.19. Vue live props are reachable — unproven on v0.1 parity, not unsupported.

### 12.21 Two corrections to the ladder from the provider audit

- **Pass 7 names a provider that does not exist.** The row reads "HTTP client + provider layer (Anthropic/OpenAI/Gemini/Ollama/**Strata**)". `strata.py` raises `ImportError` on import, is untracked in the working tree, and is **new since our base** — so it arrives on the first port-forward merge. Decision 15 must be settled before that merge, and pass 7 should not advertise it in the meantime.
- **There is no binary-asset inventory anywhere in this plan.** Roughly **1.4 GB** of ONNX models have to be placed in a desktop install, and `install.sh:481-498` pins no checksums for them while `onnx_inference_service.py:250-262` pins some. A sidecar decision (7) that never mentions model weights has not decided anything about bundle size or first-run latency.
- **The voice path has an unnamed contract:** a 503 with `Retry-After: 3` when the model is not loaded. Client-visible behaviour, and §7 does not name it.

### 12.22 The MCP surface — two unrelated subsystems, zero framework fit, and an open door that is live right now

Wave B delivered both files. `~/notes/chalie-port/17-memory-brain.md`: **50,865 bytes / 379 lines**. `18-mcp.md`: **74,613 bytes / 504 lines**, eight sections including a post-hoc addendum that reverses part of its own security analysis. Both audits finished; the crash notices that arrived afterwards were stale noise.

**MCP is not one subsystem. It is two almost-unrelated ones that share a protocol, and this document had markers for them but no spec.**

| Half | Size | Shape |
|---|---|---|
| **Inbound** — Chalie as an MCP server | **294 lines, 2 files** (`mcp_server/server.py` 277, `__init__.py` 17) | Streamable-HTTP on a dedicated port, exposing exactly **one tool**: `talk_to_chalie` |
| **Outbound** — Chalie as an MCP client | **~1,042** plus ~1k REST | `services/mcp_client_service.py` 624, `abilities/mcp_manager.py` 418, a 42-line heartbeat worker, `mcp_client_servers` + `mcp_tools` tables. Hand-rolled connect / reconnect / timeout / discovery / JSON-Schema passthrough |
| Shared registry seam | **~1,100** | `_MCPAbility` synthetic proxies, `mcp_tools activate`, the `_append_active` seam, the policy gate |

**Framework fit: none.** Zero MCP content across all 65 mirrored pages. Note the asymmetry, because it matters for rule one: **PHP Laravel has first-party MCP docs** (`laravel.com/framework/docs/12.x/mcp`); `/rust/docs/mcp.md` is a 404. **This is the first place in the entire port where rule one cannot be followed at all** — the Laravel way exists, just not in Rust. It needs an explicit written exception. Recommendation: **`rmcp`**, the official MCP Rust SDK (v3.12.1, Axum + Tokio, `schemars`-derived draft-2020-12 schemas), because Laravel-for-Rust is Axum underneath and `rmcp`'s streamable-HTTP server is a **Tower service mountable with `route_service("/mcp", service)`** — MCP could then be served off the app's existing router instead of a second listener. The community alternative, `rust-mcp-sdk` 2.1.0, ships ready-made Axum servers plus DNS-rebinding protection and OAuth, but derives schemas with its own proc macro and so does not close the schema hole.

#### The finding that is not about the port

Verified by me on this machine at 19:00 on 3 Dec, not taken from the audit:

- `netstat -an -p tcp` shows **`*.8462 LISTEN`** — an IPv4 **wildcard**, not loopback, alongside `*.8081`. `curl http://10.10.1.210:8462/mcp` returns **400**, i.e. the endpoint answers on the **LAN address**. *Method note for anyone re-checking: `/sbin/lsof` does not exist on this host, so an `lsof` probe returns nothing and reads as "not listening". That was a false negative. Use `netstat`.*
- **The transport has no authentication of any kind.** No token, no key, no HMAC, no client certificate, no IP allowlist. And this was a decision, not an omission: `backend/migrations/migration_021_drop_mcp_server_token.py` deletes the `mcp_server_token` settings row — which "held the raw token **in clear text**" — and additionally *revokes* the orphaned `wrapper_tokens` rows matching `GLOB '__mcp_server*'`, because those still passed as bearer credentials on the REST API.
- Only two gates exist, in this order: the **vault is unlocked** — an "is the memory encrypted" gate, satisfied by the owner having simply logged in on that machine — and a name-shape regex on `agent_name`. `agent_name` is caller-supplied free text that becomes the policy channel name, so an unauthenticated caller can **mint unlimited conversation lanes**. No rate limit, no per-agent registration, no quota, no concurrency cap.
- The one protection the SDK offers is switched off **on purpose**. DNS-rebinding protection auto-enables only when the bind host is loopback; `server.py:118-124` says outright, "do not 'simplify' this back to the default `127.0.0.1`". **A Rust port reaching for a secure default here silently breaks the LAN-agent feature. A port copying it verbatim inherits the exposure.** Both outcomes need a decision, which is why this is decision 21 and not an implementation detail.

**What sits behind that door.** Verified by me on the live database, read-only: the `external_agent` channel currently holds **123 `allow` + 5 `internal`, zero `deny`, zero `ask`**. Checked by name, not inferred: `bash.compound`, `bash.installation`, `bash.modify_file`, `bash.read`, `bash.remote_execution`, `bash.web_fetch`, `run_script`, `user_device`, `imessage.send`, `home.control` — every one `allow`. Layer on the **28 tools on the `INTERNAL` frozenset** (`policy_manager.py:66-73`, short-circuited at `:100-101`), which bypass the gate on every channel and are invisible in the Brain UI: `read`, `recall`, `search`, `web_fetch`, `web_browse`, `code_agent`, `subtask`, `mcp_tools`, `plan`, `find_tools` and the rest.

Stated plainly, because it deserves to be stated plainly: on the LAN today, an **unauthenticated** caller who can reach 8462 can have Chalie write, edit, move and delete files anywhere the process can reach — including the versioned SQLite databases and the `secure/` directory — run scripts and shell commands, send mail / iMessage / Telegram, control the home, mutate UniFi configuration, **register a rogue outbound MCP server** through the always-internal `mcp_manager.add` and then have the agent honour that caller's `inputSchema` verbatim, and read out memory and transcripts. Subject only to the vault being unlocked, that is **code execution from inside the house**.

It was a product decision made knowingly in migration 021, and the Rust port inherits it either way. So it has to be re-affirmed or reversed **in writing** before any MCP code is written. **This is the only item in this document that is urgent for reasons that have nothing to do with the port.**

#### Why the live policy table is not the seed file, and why it can never converge

`PolicyManager.apply_seed()` (`policy_manager.py:203-226`) is `Policy.insert_or_ignore(...)` plus a reap pass that only *deletes*. **It never updates an existing row.** Its docstring calls the seed "the source of truth"; it is not. Live state is "whatever the seed said on the day the row was first inserted, plus whatever anyone clicked in Brain, forever". Measured: **125 of 249 seed triples do not match the running system.** Every one of the 43 seeded `deny` rows for `external_agent` is `allow` live. Every `ask` on `chat` and every `deny` on `subconscious` is gone. `timer` has drifted `internal → allow`. **36 commits** have touched `policy_defaults.json`, one titled "a new install lets outside agents use the coding agent … **an existing install keeps the setting it has**" — that clause is the whole design. The only escape is `reset_to_defaults()`, which wipes the entire table: all-or-nothing, no per-channel or versioned equivalent anywhere in the tree.

**The pass-1A trap.** "One initial migration + seed" reproduces the **seed**, not today's effective policy. A fresh v2 install would be materially stricter than this machine and nobody would know why — and there is no version of the current code that converges the table, because it cannot. Decision 23.

**Three schema facts for the Rust migration.** The live column is **`setting`**, not `authorization`. There are **no timestamp columns**, so "when did this permission change" is unanswerable today — a likely v2 requirement. And **106 of the 493 live `policy` rows belong to two channels that no longer exist in `PolicyChannel`**: `discord` (24) and `subagent` (82). The initial migration must say what happens to them.

#### Other things this audit closes

- **`mcp_tools.sqlite` is a second database with DDL re-run on every open**, not in `schema.sql`, not in the `mcp_client_servers` migration. §6.2's initial-migration list names `mcp_client_servers` and **not** `mcp_tools`. Either register a second Laravel connection or fold it into the main DB — a direct consequence of decision 1, and it must not survive into the migration as-is.
- **Both `while True: sleep()` loops become ticks** — the 5-second listener reconcile (`server.py:271-277`) and the 900-second client heartbeat. Non-negotiable caveat: ticks run in `serve` **and in every queue worker**, so each needs `.when(|host| host.is_server())` or several processes race to bind. That deletes `McpListener`'s lock and its dead-thread recovery for free. Related: the listener re-reads `mcp_server_enabled` / `mcp_server_port` from `settings` **every five seconds** and defaults to **enabled when the row is missing** — verified live, `mcp_server_port = 8462` exists and `mcp_server_enabled` does not. So deleting that row re-opens the door inside 5 s with no restart.
- **`ask` on an agent-to-agent channel is an unbounded hang** — `policy_manager.py:29-33` parks the turn "with no time limit, until the user replies or dismisses" — and lazily created MCP policy rows **default to `ask` on a miss** (`models/policy.py:53-71`). A fresh install is therefore exposed to a park-forever denial of service; this install is exposed to the opposite, having zero `ask` rows.
- **Remote `inputSchema` is stored verbatim and fed to the model as a tool definition** — no size cap, no keyword filtering, no `$ref` resolution. `_MCPAbility.UNTRUSTED_CONTENT` is the only mitigation. Needs a bound and a normalisation step: new work, not a port.
- **The largest MCP block is not the protocol.** Pass 4 — crate selection, mount, session lifecycle, schema bridge — replaces ~1,050 lines and is currently the only pass in the ladder with **no named owner**. The bigger block is the registry / gate / proxy machinery, which has no framework equivalent at all and sits inside the still-unowned 213-file agent-runtime scope.

### 12.23 The search sync engine — one daemon thread, one scan at boot, and a hole nothing can heal

The second half of the memory and Brain audit, and it corrects the *shape* of something this plan stated twice.

**There is no indexing subsystem with a cadence.** `SearchExpanderService.run()` calls `_self_heal()` **exactly once**, at thread start, then blocks on a Python `Event` forever. No cron, no timer, no per-row retry, no dead-letter queue. For the record, `cron/__init__.py:25-30` registers exactly **four** jobs — `ScheduledItemsDispatcherJob`, `CapabilitySyncJob`, `GarbageCollectionJob`, `MemoryHygieneJob` — and none of them touches search indexing; the minute-aligned `cron/runner.py` poller never does either. It is **one supervised daemon thread**, spawned by `WorkerManager.spawn_service` inside the same single process that serves Flask, respawned only when it dies — and a respawn re-runs `run()`, therefore re-runs self-heal. **That is the only mechanism that ever re-scans.**

**Registration failure is invisible.** `_try_register` (`run.py:533-541`) wraps import plus `getattr` in a `try` whose sole consequence is `logger.warning("[Startup] %s registration failed")`. **A failed import means no indexing thread exists for the whole life of the process, and `/health` still reports fine.** Given decision 6's `vec0`-loading uncertainty, that is exactly the failure mode spike 0a should be designed to surface, and the strongest argument in this document for putting indexing behind a health signal.

**The sync predicate is existence, never freshness.** `indexed_at IS NULL` OR "a declared vec lane is missing". At `search_expander_service.py:215` the expander guards with `if exists: continue`, then writes `INSERT OR REPLACE INTO {lane.table}` at `:227-231`. So it can only **fill a missing** vector, never refresh a stale one — and **nothing in the entire system refreshes a vector when the underlying text is edited.** The tree contradicts itself here: `_vec_upsert.py` (26 lines) exists precisely to document that "`INSERT OR REPLACE` on a vec0 virtual table raises `UNIQUE constraint failed on <table> primary key` … a 'REPLACE' write never updates anything and the table silently keeps the previous vector once the caller's warning-net absorbs the error" — and it is **not imported by the expander**. Same duplication on the FTS side: the external-content `'delete'` contract exists twice, `_fts_delete.py:19-38` and `search_expander_service.py:290-304`, both with the same swallow-to-plain-`DELETE` fallback.

**The one permanently unrecoverable hole: `scheduled_items`.** Verified at base. `scheduled_items` has **no `indexed_at` column** (`schema.sql:192-207`) and is **not registered** in `contracts/search_config.py`, which registers exactly three base tables — `data_graph`, `memory_graph`, `memory_map`. Therefore **no predicate can ever find a schedule missing its vector.** Its two write paths also fail differently: the **REST** path commits the row, then hands the embedding to a **detached daemon thread** (`api/endpoints/scheduler.py:144-147`, `name="scheduler-embed"`, `daemon=True`) and returns 201 without joining — if the process exits first the embedding is lost **silently and forever**, the schedule still fires, it is just permanently invisible to the semantic dedupe read at `scheduled_item.py:126-146`. The **ability** path instead calls it inline, blocking the tool call on ONNX inference inside a `try` that swallows to a warning. Deletes are done right on both paths, credit where due: row delete plus `delete_embedding` wrapped in one `Database.transaction()`.

**A singleton hazard the port would inherit silently.** Any `enqueue()` happening *before* the worker thread starts resolves `_get_service()` and creates instance **A**; `search_expander_worker()` then overwrites the module singleton with **B** under `_instance_lock`. B waits on its own Event, and A's `event.set()` never wakes it. The items survive in a shared list, but only drain when some later enqueue or self-heal happens to set B's event.

**One number spike 0a's brief was missing.** Every `vec0` table here is a single-column `float[768]` with **no auxiliary columns, no partition key, no explicit distance metric** — so the default **L2 (euclidean)** metric and a **flat brute-force** index. No `+vss` ANN and no `distance_metric=cosine` anywhere in the checkout. The Laravel docs' vector example uses cosine. If v2 wants cosine or ANN, that is a schema change plus a full re-embed — **not a port.**

**The counts reconcile with §12.19; there is no contradiction.** The audit says 4 FTS5 / 7 vec0, this plan says 3 + 1 and 6 + 1. Same objects, different denominators: `file_index_fts` lives in a separate database and is created at runtime by `services/file_index_service.py:28`, and `example_embeddings` is a **build artefact** that `utils/generate_search_cache.py:40` drops and recreates every run. Neither belongs in the initial migration.

**What this changes in the ladder.** Pass 8 gets a **tick and a health signal**, not a thread — and because ticks are near-free in the framework, self-heal stops being boot-only. That is a genuine improvement over the Python rather than a translation, and the first place in the port where the queue-and-tick story buys correctness instead of just deleting code. Whether v2 also fixes the freshness gap and the `scheduled_items` hole is decision 24.

### 12.24 The first backend drift, and it lands inside §12.16

`28fb4838`, Dylan, 15:28 on 3 Dec. Three files: `backend/services/turn_handover_service.py` (+106), `backend/services/transcript_service.py` (9), `backend/tests/test_turn_handover.py` (+183).

**What changed.** A mid-turn hand-over is now assembled only from what the turn's last request already carried — that thread's history above the compaction point, this exchange's replies and tool results, its input, and the hand-over it is already carrying. Earlier turns on the channel stay out, "since folding them is the history compactor's job". The invariant the message states is the valuable part: a hand-over "can therefore never be larger than a request the provider just accepted". Previously it read every row and tool result of the whole turn, including already-compacted work, and "reached nearly double the context window".

**Consequences.**

- **Pass 7's hand-over spec must be written against the new shape**, not the base. §12.16 describes the turn loop as it stood at `cf9fa264` and the compaction story inside it has now moved. Do not port the old algorithm and then fix it.
- **Port the invariant, not just the code.** "Never emit a context larger than one the provider just accepted" is a correctness property worth writing as a test in Rust. It is also the third distinct place this audit trail has met context growth — the poisoned long-running thread and the two container OOM kills are the same failure class seen from the operations side.
- **The test file grew 183 lines in the same commit**, so §12.17's test-port count is already stale. Re-measure at every rebase, as §1 says.
- Pass 1A and 1B still unaffected: no schema, no migration, no controller.

---

### 12.25 The MCP ingress carries no auth by design — and the policy channel meant to gate it is fully open on this machine

Measured live on 3 Dec at 19:22, read-only, against the running install (`~/.chalie/app/data/chalie-1.4.1.sqlite`, PID 1293). Everything below is a measurement or a citation, not an inference — except where explicitly marked.

**The ingress.**

- `lsof` shows `Python 1293 … TCP *:8462 (LISTEN)`. PID 1293 is `run.py --port=8081 --host=0.0.0.0` — the same process serves the API and the MCP server, and **both are bound to all interfaces**. `curl` answers `server: uvicorn`.
- `mcp_server/server.py:11-13` states it plainly: *"Streamable HTTP on a dedicated port (default 8462). The transport carries no authentication of its own: what an external agent may do is decided per tool by the external-agent policy channel. While the vault is sealed every tool…"* The gate is therefore **the policy table, and nothing else**.
- `mcp_server/server.py:119-125` makes the bind deliberate: `host="0.0.0.0"` is *"load-bearing, not cosmetic"*, because the SDK auto-enables DNS-rebinding protection — `allowed_hosts` locked to loopback — **only** for a loopback bind. Passing the real bind host switches that protection off. So a browser on any LAN device can also reach it.
- `settings` holds one MCP row: `mcp_server_port = 8462`. There is **no `mcp_server_enabled` row**, and the reader at `server.py:165-169` treats absent rows as the defaults — enabled, on 8462.
- Handshake proof: an unauthenticated `initialize` to `http://127.0.0.1:8462/mcp` returned a session id and `serverInfo: {"name":"chalie"}`; the follow-up `tools/list` returned the full catalogue. **No token was offered or required.** I did not issue a `tools/call`, so tool *execution* through that path is not demonstrated — only reachability and enumeration.

**The gate.** `policy` is the live table; columns are `channel`, `permission`, `setting` — not `authorization`.

| Measurement | Value |
|---|---|
| Live `policy` rows | 493 |
| Live `external_agent` rows | 128 |
| …by setting | **123 `allow`, 5 `internal`, 0 `deny`, 0 `ask`** |
| Seed rows in `policy_defaults.json` | 249 (keys `channel`/`permission`/`setting`; channels `chat`, `external_agent`, `subconscious` only) |
| `external_agent` + `deny` in the **seed** | **43** |
| …of those 43 that are `deny` **live** | **0** — every one is `allow` |
| Seeded triples present live that disagree with live | **125 of 249** |

The 43 include `bash.compound`, `bash.installation`, `bash.modify_file`, `bash.read`, `bash.remote_execution`, `bash.web_fetch`, `run_script`, all 7 `email.*`, all 5 `calendar.*`, `contacts.*`, `imessage.send`, `telegram.send`, `home.control`, `home.trigger_automation`, all 12 mutating `ubiquiti.*` operations, `list.delete`, `schedule.create/update/cancel` and `user_device`.

**The mechanism, confirmed in source.** `PolicyManager.apply_seed()` (`services/policy_manager.py:203-226`) runs every boot. Its own docstring says pass 1 is *"INSERT-OR-IGNORE every seeded row — this is the source of truth"*, but `insert_or_ignore` never touches an existing row's `setting`; pass 2 (`delete_unseeded`) only removes permissions absent from the seed and not MCP-created. **A seed tightening therefore never reaches an existing install** — the one-way ratchet is that the seed can add and retire, but can never re-tighten. The only lever back is `reset_to_defaults()` (`:227-229`), which is `clear_all()` then `apply_seed()` — it wipes every deliberate grant alongside the drift.

**Honest caveats.** (i) Whether the vault is sealed right now is **not measured** — I queried `settings` for vault/lock keys and got nothing, so the code's "while the vault is sealed every tool fails" is a citation, not a live state. The app is serving normally, which implies the vault is open, but that is inference. (ii) This is a finding about **this machine**, not about the plan's correctness. (iii) The plan's own numbers are not wrong, they are just incomplete: the earlier 34 default-deny / 43 external_agent-deny counts describe the seed file, and any port that reproduces the seed reproduces a **stricter** policy than the box actually runs today.

**What v2 must decide.** Reproducing `apply_seed`'s insert-or-ignore semantics reproduces this drift permanently. Two things the Rust port should not inherit: a boot seed that can never re-tighten a row, and an unauthenticated ingress whose only defence is a table that silently diverges from its own defaults. Laravel's answer to the first is a versioned data seeder per release rather than a boot-time converge; the second is an ingress token at minimum, bound to loopback by default with an explicit opt-out for LAN use. **New decision 25.**

### 12.26 The second backend drift: the provider retry policy, and it invalidates §12.10's failure model

`2b4d7f27`, Dylan, 19:02 CET on 3 Dec. Two files: `backend/controllers/message_processor.py` (+78), `backend/tests/conftest.py` (+14).

**What changed.** A failed provider send is now retried **10 times** with exponential backoff — 1 s, then double the previous wait each time, capped at **512 s**, "about 17 minutes in all". Before this commit it was **3 back-to-back attempts** with no wait, which "all failed within a fraction of a second whenever the model server was restarting or briefly down, and turns, subagents above all, crashed". A Stop or cancel issued during one of those waits ends the turn **within a second**, rather than after the wait.

**Consequences for the port.**

- **§12.10's provider-layer description is now stale at the boundary that matters.** The audit measured retry shape at `cf9fa264` (three immediate attempts). The Rust `ProviderClient` trait (decision 16) must carry a 10-attempt, 1 s → 512 s backoff schedule as *behaviour in the boundary*, not as caller-side boilerplate — otherwise the port regresses a reliability fix that exists specifically because the model server restarts.
- **The 17-minute figure is a process-model input, not a detail.** A turn that can legitimately sit in backoff for ~17 minutes changes what "alive" means in §12.9, and it interacts with the desktop sidecar's health/ready polling: a worker parked in provider backoff is not dead, and a supervisor that treats it as such will kill a turn that was about to recover. Relevant to decision 8, and to whatever watchdog the sidecar ends up with.
- **Cancellation must be honoured inside the wait.** The "Stop ends the turn within a second" property is a deliberate behaviour with a test behind it; in Rust it is a `select!`/`tokio::time::sleep` race against a cancel token, not a sleep loop. Port the property, write the test.
- `conftest.py` (+14) means the **test harness itself** gained fixtures for this. §12.17's counts move again — re-measure at rebase, per §1.

Pass 1A/1B still unaffected: no schema, no migration, no HTTP route.

**Re-check, 4 Dec 08:00 CET.** The §12.25 exposure is unchanged and still live: `lsof` shows `Python 1293 … TCP *:8462 (LISTEN)`; `settings` still carries `mcp_server_port=8462` and **no** `mcp_server_enabled` row; `external_agent` policy still reads 123 `allow` / 5 `internal` / **0 deny / 0 ask**. No mitigation has been applied.

### 12.27 Decision 18 — LOCKED, and it is none of A, B or C

Dylan, 4 Dec 08:15 CET. Spec, close to verbatim: **transition to the Laravel migration model; completely drop the fresh-db + data-copy model.** On a release/update, **always take a full copy of the database and keep it as a safe-keep**, so a revert to an earlier version is possible. **No retrieval tooling** — the file is simply there, and whoever runs Chalie can fetch it by hand and bring Chalie back to a previous version. **Exactly one backup at a time**: three updates means the first backup was overwritten by the second, while the third version is the live one.

| | Schema truth | Upgrade | Rollback | Retention |
|---|---|---|---|---|
| **D — locked** | ordered Laravel migrations, **one live file** | `migrate` in place, forward-only | **manual file restore**, no tooling | **1** safe-keep |

**What dies.** `versioned_database_service.py` (**728 lines**) — the whole table-by-table copy-forward, the corrupt-table isolation, the `.incomplete-<timestamp>` aside, the retention-3 prune; `schema.sql` as schema source of truth; `backend/migrations/runner.py` with its 26 ledger steps and `_LEGACY_STEMS`; the `database_lineage` table; the per-release filename itself — `FileMapperService` builds `data/chalie-<version>.sqlite` at `:25, :54, :71` and recognises release files at `:80`, all of which goes; the virtual-table carry rules (vec0 rows copy, fts5 rebuilt) and the `sqlite_sequence` carry, because there is no second file to carry between.

**What survives, shrunk to one job.** The safe-keep. Use SQLite's **online backup API**, not `cp` — and the prior art is already inside Chalie: `services/snapshot_service.py:186-190` opens both ends and calls `src_conn.backup(dst_conn)`, its own comment reading *"file via the backup API — yields a clone with no sidecar files"*. A plain copy would be torn: the live file has `-wal` (6,006,992 B) and `-shm` beside it right now, and a stale sidecar replayed onto a restored file puts the dead database's frames back into it.

**Measured sizes, live at 08:05 CET.**

| File | Bytes | MB |
|---|---|---|
| `chalie-1.4.1.sqlite` (live) | 743,301,120 | 743.3 |
| `file_index.sqlite` | 5,887,430,656 | 5,887.4 |
| `mcp_tools.sqlite` | 212,992 | 0.2 |
| three release DBs on disk today | 2,066,518,016 | 2,066.5 |

Main-only safe-keep: live + 1 = **1,486.6 MB** — a 580 MB saving against today. Volume: 471,482 MB total, 361,380 used, **72,089 MB available**.

**The gap his wording leaves — new decision 27.** Only the main database is versioned today: `versioned_database_service.py` never mentions `file_index` or `mcp_tools`, so those two are shared across releases and never copied. If the safe-keep is main-DB-only, a manual restore leaves `file_index.sqlite` at the newer schema against an older main DB. If it covers all three: **6,630.9 MB live + the same again as a safe-keep = 13,261.9 MB**, roughly 18% of the free space on the mini. Which set does the safe-keep cover?

**Second gap — new decision 26.** One safe-keep is a one-release window, and it is only a rollback if the **older binary** still exists: restore the file, install the previous build. Today's install is `curl | bash` against latest with no pinned per-release artifact. Related and unverified: the vault key material is **not in the database** — `services/vault_service.py:13` says the key-material backup lives under `data/secure/`, with its own retention of 6 (`_BACKUP_RETENTION = 6` at `:36`, pruned at `:473`). A DB-only safe-keep therefore does not carry key material, and `:295` has an explicit `UNRECOVERABLE — the vault key is corrupted` path. Whether an old database plus whatever key backups survived is always a valid pairing is **not verified here**, and needs to be before anyone trusts a hand revert.

**Why the safe-keep is load-bearing, not decoration.** ~~Laravel wraps each migration in a transaction and SQLite does support transactional DDL — except for FTS5 and `vec0` virtual tables, which cannot be created inside one~~ — **that reason is withdrawn by §15.2**: both kinds of virtual table were created inside the migration transaction without error. The safe-keep stays mandatory for a *measured* reason instead: **when a migration fails, every migration before it stays applied and recorded, the one live file is left at a partially-built schema, and nothing undoes them**; and a migration written with `&AnyConnection` does not roll back even its own writes (`fail_tx` left 0 rows, `fail_nontx` left 1). That is precisely the failure the copy-forward's corrupt-table isolation defended, and precisely why the in-place converge shipped in 1.3.0 and *was reverted*. The pre-DDL copy is the replacement for that protection, and it must be taken **before** any DDL, not after.

**One free property.** Laravel's migration ledger lives in the database file itself, so a restored safe-keep carries its own migration state. There is no separate bookkeeping that can disagree with the schema it sits beside. §15.2 confirms this live: the failing migration was the only one absent from `migrations`.

**Spike 0a is now mandatory and its wording sharpens.** `vec0` loads through Laravel's SQLite driver; the virtual table is created inside a migration; one KNN query; survival across an alter-table against a trigger; and a pre-DDL copy tested against a database carrying fts5 and `vec0` shadow tables. Under option D the ATTACH-a-second-file half of the spike **falls away** — there is no second live file any more. **Part 1 (the first three) is answered in §15; Q4 and Q5 run as #215.**

## 13. Decision ledger delta, 3 Dec afternoon

One new decision, two status changes, one sharpened spike.

| # | Change |
|---|---|
| **20** | **New.** Do `episodes_fts` + `episodes_vec` (never read) and `lists_vec` (written, never read) get ported, or deleted in v2? Gates the initial migration's virtual-table list and the size of spike 0a (§12.19) |
| 7 | Moves from *open, mechanics unknown* to **mechanics verified, waiting on 8**. Remaining blockers: the missing `shell:allow-execute` scope, the library-validation entitlement if `vec0` is `dlopen`ed, and the process-set question (§12.18) |
| 12 | Now coupled to 6: on a shipped Mac, `dlopen`ing a SQLite extension under hardened runtime **is** a signing-and-entitlements decision. Run spike 0a inside a signed bundle (§12.18) |
| 10 | Upstream Vue packages verified live — safe to lock (§12.20) |
| **25** | **New.** Does v2 keep a boot-time `apply_seed` that can never re-tighten a row, and an MCP ingress with no auth of its own? Measured live: 125 of 249 seeded triples disagree with the running table, all 43 seeded `external_agent` denies are `allow`, and `*:8462` answers an unauthenticated `tools/list`. Gates the seeder design and the ingress contract (§12.25) |

**Wave B is closed.** `17-memory-brain.md` (379 lines / 50,865 bytes) and `18-mcp.md` (504 lines / 74,613 bytes, §0–§8) both landed intact. The two crash notices that arrived afterwards were stale — the files predate them, and `18-mcp.md` §8 is an addendum written by the agent against its own §5(d), correcting it. Cross-checked here: §12.23's "one daemon thread, one scan at boot" agrees with `17-memory-brain.md` §10, and §12.25's counts agree with `18-mcp.md` §8 line for line.

## 14. Addendum, 4 Dec morning — decision 18 is answered, and the ladder is unblocked

| # | Change |
|---|---|
| **18** | **LOCKED by Dylan.** Option **D**: Laravel migrations in place, forward-only, one live database file, plus **one** rolling safe-keep taken before any DDL. No restore tooling. Full spec, the deletion list and the measured sizes in §12.27. **Pass 1A is no longer blocked.** |
| **26** | **New.** Is there a pinned, per-release binary artifact? One safe-keep is a one-release window only if the previous build can still be obtained, and the vault key material lives outside the database (`vault_service.py:13`, retention 6 at `:36`) with an explicit `UNRECOVERABLE` path at `:295`. Gates whether "manual revert" is real or aspirational (§12.27) |
| **27** | **New.** Does the safe-keep cover only `chalie-<version>.sqlite`, or also `file_index.sqlite` (5,887.4 MB) and `mcp_tools.sqlite`? Main-only = 1,486.6 MB and an older main DB against a newer file index. All three = 13,261.9 MB against 72,089 MB free (§12.27) |

**Wave C re-scoped.** Candidate (1) is answered and closed. The one job that now runs is **spike 0a** — `vec0` through Laravel's SQLite driver, virtual table inside a non-transactional migration, one KNN query, alter-table against a trigger, and a backup-API copy against a database carrying fts5 and `vec0` shadow tables. Under option D the ATTACH-a-second-file half of the spike falls away. It runs in a scratch directory outside the repo: `rust/` stays plan-only until the move-out phase.

**Still gated behind decision 8** (process model): the desktop/sidecar chain (7), the signing question (12), and the signed-bundle half of the `vec0` question (6). Candidate (2), the decision 25 ingress and seeder design, stays queued and unstarted — decision 25 gates no pass, and it is now coupled to 18: a versioned per-release seeder is much easier to justify once migrations own the schema.

---

## 15. SPIKE 0a, part 1 — measured 4 Dec: `vec0` works through Laravel-for-Rust, and it needs no dynamic loading at all

Harness: `~/dev/chalie-lab/rust-spike-0a` — scratch, outside both repos. Nothing was written into `chalie` or `chalie-rust`. `code_agent #214` completed Q1–Q3 and crashed before Q4/Q5; the crash notice was, again, noise — the logs and the `.sqlite` files were already on disk. Everything below is read off the logs that run produced (`out/q1_*.log`, `out/q2_*.log`, `out/q3_static.log`) plus my own re-probe of the surviving database files with `sqlite3 "file:…?mode=ro"`.

**Versions measured, not assumed.** `laravel-rust =0.2.0` (`default-features = false`, feature `database-sqlite`), `sqlx =0.9.1` (features `sqlite`, `runtime-tokio`, `sqlite-bundled`, `sqlite-load-extension`), `libsqlite3-sys =0.40.0`, `sqlite-vec =0.1.9`. `SELECT sqlite_version()` → **3.54.1**; `pragma_compile_options` → `ENABLE_FTS5`, `ENABLE_LOAD_EXTENSION`. Because the amalgamation is compiled in, **the SQLite version v2 ships is fixed at build time** — no dependence on the macOS system library. That is worth having independently of everything else in this section.

### 15.1 Q1 — how `vec0` reaches the framework's pooled connections

| Path | Measured result |
|---|---|
| **Static** — `sqlite-vec`'s C compiled into the binary, registered process-wide with `sqlite3_auto_extension(sqlite3_vec_init)` | `pragma_module_list` → `fts5` **and** `vec0`; `vec_version()` → `v0.1.9`; `CREATE VIRTUAL TABLE docs_vec USING vec0(body_embedding float[4])` → OK, 5 objects in `sqlite_master`. **No shared library, no `load_extension`, no `dlopen`.** |
| **Dynamic** — `SqliteConnectOptions::extension_with_entrypoint("vec0.dylib", "sqlite3_vec_init")` | Same output as static — **but the test does not isolate the dylib**, because the static crate is linked into the same binary. Treat the dylib path as unproven. |
| **SQL load** — `SELECT load_extension(…)` via `ConnectionConfig::initialize(sql)` | Every probe → `pool timed out while waiting for an open connection`; the database file is **0 bytes**. The path does not boot. |
| SQL `load_extension('definitely-not-a-module')` | `not authorized` in **every** mode, including the static one. sqlx compiles SQLite with `ENABLE_LOAD_EXTENSION` but never authorises the SQL function. |
| **None** | `fts5` only; `vec_version()` → `no such function`; `CREATE VIRTUAL TABLE … vec0` → **`no such module: vec0`** — the exact Python-side failure, reproduced on the Rust side. |

**Consequence — decisions 6 and 12 lose their hardest half.** The whole signing argument in §12.22 hangs on a sidecar that `dlopen`s a SQLite extension `.dylib` failing macOS **library validation** under `hardenedRuntime`, unless that `.dylib` carries the same Team ID or `com.apple.security.cs.disable-library-validation` is supplied. The static path has nothing to `dlopen`. **That entitlement and the same-Team-ID constraint on a `vec0.dylib` fall away.** Decision 12 keeps its Developer ID, notarisation and updater obligations; decision 6's remaining half — does this hold **inside a signed `.app` bundle** — is still untested, because none of this ran inside one.

Crate fact, ~~agent-reported and not re-verified by me~~ — **now verified by me, and the reason is worse than reported.** See §15.6: `0.1.10-alpha.4`'s `sqlite-vec.c` `#include`s **four** files that are not in the published package, and `cc -fsyntax-only` fails on the first of them. The `=0.1.9` pin is correct.

### 15.2 Q2 — virtual tables inside migrations, and what actually rolls back

Three migrations (content table, FTS5 external-content, `vec0`) applied cleanly and were recorded in `migrations` with `batch = 1`; `PRAGMA integrity_check` → `ok`. This held for **both** migration signature shapes: `&mut AnyTransaction<'_>` (the framework wraps it in a transaction) and `&AnyConnection` (it does not).

> **The blanket claim in §4 and §6.3 that "SQLite will not create a virtual table inside a transaction" is withdrawn.** It is not true of laravel-rust 0.2.0 over sqlx 0.9.1 with the bundled amalgamation. `2026_12_02_000600_create_search_tables` does **not** have to be non-transactional. The transaction lever is chosen **per migration by its function signature**, not by config.

Rollback, re-probed by me on the two files the agent left behind — a fourth migration that writes a row and then fails on a missing table:

| Set | `SELECT count(*) FROM docs` | Meaning |
|---|---|---|
| `fail_tx` | **0** | the failing migration's own write rolled back |
| `fail_nontx` | **1** (`written before the failure`) | the non-transactional shape rolls back nothing |

In both, migrations 1–3 stayed applied **and recorded**; the failing one was not recorded; `integrity_check` → `ok`. With no extension at all, migration 3 fails `no such module: vec0`, migrations 1–2 are recorded, integrity `ok` — a `vec0`-less boot is possible but leaves a permanently half-built schema.

**This changes the rationale for the safe-keep, not the verdict.** §12.27 justified it as "DDL can't be transactional". The measured reason is instead: **a failed run leaves the one live file at a partially-built schema, and nothing undoes the migrations that already succeeded**; and any migration deliberately written non-transactional does not roll back even its own DML. The pre-DDL copy is still mandatory under option D.

### 15.3 Q3 — real KNN and real FTS through the framework's own APIs

5 migrations (content table, FTS5, `vec0` L2, `vec0` cosine, three FTS sync triggers), 5 docs, `float[4]`:

- Writes into the `vec0` companion work through **both** `db::query!` with a bound little-endian blob and `db::table().insert(values!)`. Round trip is exact: `[1,0,0,0]` in → `[1.0, 0.0, 0.0, 0.0]` out.
- KNN by blob: `WHERE body_embedding MATCH {blob} AND k = 3 ORDER BY distance` → `1 / 0.0`, `3 / 1.0`, `5 / 1.4142135`. Identical through the query builder, and identical joined to `docs` so a hit resolves to its content row.
- KNN by text form `vec_f32('[1,0,0,0]')` also works — handy for hand-written debug queries.
- Cosine distances: `0.0 / 0.2928932 / 1.0 / 1.0 / 2.0`. L2: `0.0 / 1.0 / 1.4142135 / 1.4142135 / 2.0`. Both match the expected values the harness computed independently. **The distances are correct, not merely non-erroring.**
- Guardrails are hard errors, so they become testable invariants: no `k =` and no `LIMIT` → `A LIMIT or 'k = ?' constraint is required on vec0 knn queries.`; a 3-dimension query against `float[4]` → `Dimension mismatch for query vector for the "body_embedding" column. Expected 4 dimensions but received 3.`
- FTS5 external-content plus the three sync triggers: `MATCH`, `highlight()` and a join back to `docs` all work; an `UPDATE` surfaced the new term `rye`, dropped the old `sourdough`, and a `DELETE` removed the row from the index.

**The finding that decides the shape of the Rust search layer:** the framework's own search surface is **not available on SQLite**.

- `db::table("docs").similar_to()` → `vectors run only on PostgreSQL with pgvector and on MariaDB 11.7 or later`
- `col("body_embedding").cosine_distance()` → the same
- `db::search()` → `full-text search runs only on PostgreSQL and MySQL, not SQLite`

So `laravel-rust-search` is **out**. Every vector and full-text query in v2 is hand-written SQL issued through the framework's connection. The Laravel-native way, for search on SQLite, is a thin Chalie-owned repository layer over `vec0` and FTS5 — not a framework feature. This closes the tempting shortcut and settles what that layer is.

### 15.4 Q4 — the alter-table trap: the framework rebuilds, and it carries the companions with it

Spike 0a is **closed**. #215 died after writing `src/q4.rs` but never compiling it, and `src/q5.rs` was a 71-byte stub, so I ran both halves in-process against the warm cache rather than spending another agent on them. `q4.rs` needed two fixes before it built — `application.command()` cannot be called from inside `Application::scope` (the app is moved into the scope), and `db::listen()` can only be registered *inside* one. Both are API-shape facts worth knowing for the port.

Q4 runs as two invocations against **one** database file: `setup` creates the companions and fills them, `alter` applies a later ALTER-shaped change to the file that already holds them. That is exactly the deploy shape decision 18 chose.

**What each shape of `schema().alter()` emits**, from `to_sql()`, not executed:

| Shape | Measured |
|---|---|
| add a nullable string column — the shape a normal `add column` migration uses | **one statement**: ``alter table `docs` add column `note` varchar null``, wrapped `BEGIN` … `COMMIT`, followed by `pragma foreign_key_check` |
| drop a column · `->change()` on an existing column · add a timestamp with `DEFAULT CURRENT_TIMESTAMP` · add a column plus a foreign key | `to_sql()` **refuses**: `SQLite makes this change from the table's current definition, so it has no SQL until it runs`. These run through a read-modify-write rebuild at execution time. There is no `--pretend` equivalent for them on SQLite |

**The rebuild, run for real** (`schema().alter` with `->change()`), every statement as the framework's own query listener saw it:

`BEGIN` → read the table's current definition from `sqlite_master` → read every `index` and `trigger` definition for that table → `pragma_table_xinfo` → `pragma foreign_keys` → create ``main`.`__temp__docs`` with the new definition → ``insert into `main`.`__temp__docs` (`id`, `body`, …) select `id`, `body`, … from `main`.`docs` `` — explicit column list including `id`, so **rowids are carried** → `delete from sqlite_sequence where name = '__temp__docs'` → `insert into sqlite_sequence (name, seq) select '__temp__docs', seq … where name = 'docs'`, so the **AUTOINCREMENT counter survives** → ``drop table `main`.`docs` `` → read `pragma legacy_alter_table`, set it `on`, `rename to docs`, set it back `off` → **re-`CREATE TRIGGER` for every trigger, from its stored text** → `pragma foreign_key_check` → `COMMIT`.

Measured across that rebuild on two companion shapes:

| Probe | `vec0` shape (`docs` + `docs_vec` + 5 shadow objects + a trigger whose body names `docs_vec`) | FTS5 shape (3 external-content sync triggers) |
|---|---|---|
| triggers on `docs` | 1 → 1, stored text byte-identical | 3 → 3, all re-created |
| companion objects | 5 `docs_vec*` before, 5 after | 5 `docs_fts*` before, 5 after |
| companion contents | `docs_vec` 5 rows → 5, blobs intact | `MATCH 'napa'` 2 rows → 2; `MATCH 'rye'` (only present because the update trigger fired) 1 → 1 |
| KNN after the rebuild | rowid 1/3/5 at `0.0 / 1.0 / 1.4142135` — identical to before | — |
| health | `integrity_check` `ok`, `foreign_key_check` empty, `docs` 5 rows, rowids preserved | same |

**The trap the Python port works around has no counterpart to port** — *for the `alter()` builder path only; see §15.7 (1) before writing a migration that uses the table-closure form.* `backend/migrations/connection.py` exists because SQLite re-parses trigger text when the trigger's table is altered and the Python runner was losing them. laravel-rust 0.2.0 reads the triggers out, does the copy rebuild, and re-creates them from stored text. Decision 18's migrations-in-place is therefore **safer than §12.27 assumed**.

**Two gaps I did not close**, and they are the ones to test before trusting the rebuild: `docs` carried **no explicit indexes**, so index carry-over is implied by the listener reading `type in ('index','trigger')` but never proven end to end; and no rebuild was ever applied to a virtual table itself — moot for `ALTER`, but it means "what happens to a `vec0`/FTS5 companion when its content table is rebuilt" is answered only for a 5-row index, not for a real memory table.

### 15.5 Q5 — the pre-DDL safe-keep: a plain `cp` loses committed rows **silently**, and a foreign `-wal` is not replayed

Same harness, WAL mode (`journal_mode=wal&synchronous=normal` in the DSN), same fts5 + `vec0` + shadow-object + vec-mentioning-trigger shape. Seed 5 rows, then 3 more in a phase that deliberately **does not** probe `wal_checkpoint` — a PASSIVE checkpoint pulls every frame into the main file, and that is precisely the state in which `cp` happens to be safe, so measuring there proves nothing.

On disk, live database at **8** rows: main **81,920 B**, `-wal` **329,632 B**, `-shm` **32,768 B**. All three copies taken while one connection was open:

| Copy | On disk | Reopened: `integrity_check` | `docs` / `docs_vec` / `docs_fts` |
|---|---|---|---|
| plain `cp` of the main file only — what a shell `cp`, a `tar`, or a naive backup does | 81,920 B, no sidecars | **`ok`** | **5 / 5 / 5 — three committed transactions silently gone, no error, no corruption signal** |
| `VACUUM INTO '…'` through the framework's own connection | 81,920 B, no sidecars | `ok` | **8 / 8 / 8** |
| SQLite online-backup API, `sqlite3_backup_init` / `step(-1)` / `finish` via `libsqlite3-sys` | 81,920 B, no sidecars | `ok` (`backup_step rc=101` = SQLITE_DONE, `backup_finish rc=0`) | **8 / 8 / 8** |
| control: main plus its **own** `-wal`, both copied | both present | `ok` | 8 / 8 / 8 — consistent, but copying a pair without a lock is a race you cannot win |

**This is the decision-relevant half of decision 18.** §12.27 said a plain `cp` "would be torn". Measured, it is worse than torn and better than corrupt: it is **silently stale**, and `PRAGMA integrity_check` — the check v2 would naturally run on a safe-keep — says `ok`. A safe-keep must be `VACUUM INTO` or the backup API, never a file copy.

> **Correction to what I told you on 4 Dec morning.** I said "a stale sidecar replayed onto a restored file puts the dead database's frames straight back into it". Tested, that is **wrong**. I paired a generation-1 main file with a `-wal` copied from a **different** database file: SQLite refused it — 5 rows, `integrity_check` `ok`, nothing resurrected, and it built a fresh 32,768 B `-shm` for the pair. The WAL header is validated against the database, so a mismatched sidecar is ignored rather than replayed. The real hazard is **staleness of the copy**, not resurrection from the sidecar. `snapshot_service.py:186-190` choosing `src_conn.backup(dst_conn)` was right, for a slightly different reason than I gave.

**Recommendation, pending your word: `VACUUM INTO`.** One statement through the framework's connection, no `unsafe`, no second handle, no FFI — and it yields a defragmented copy with no sidecars, which is exactly what `snapshot_service.py`'s own comment asks for. The backup API needs the source reopened through `libsqlite3-sys` because sqlx does not expose the raw handle; that is the kind of thing v2 should avoid unless it is needed.

### 15.6 Two facts that gate the build itself, not the schema

- **The framework demands a newer Rust than this machine has.** `laravel-rust 0.2.0` and its 21 sub-crates declare `rust-version = "1.99"`; rustc/cargo here are **1.96.0**. Cargo refuses outright — `rustc 1.96.0 is not supported by the following packages … Either upgrade rustc or select compatible dependency versions`. Neither `[resolver] incompatible-rust-versions = "allow"` in `.cargo/config.toml` nor `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow` suppresses it; only **`cargo --ignore-rust-version`** does, and with it the entire spike compiles and runs on 1.96.0. v2 needs a `rust-toolchain.toml` pinning **≥ 1.99**, and can record that 1.96.0 is known-good in practice.
- **The `sqlite-vec =0.1.9` pin is correct, not cargo-cult.** I fetched `0.1.10-alpha.4` from `static.crates.io` and read it: its `sqlite-vec.c` has **four** includes of files absent from the package — `sqlite-vec-diskann.c` (line 3772), `sqlite-vec-ivf-kmeans.c` (4893), `sqlite-vec-ivf.c` (4894), `sqlite-vec-rescore.c` (7644). The package ships only `sqlite-vec.c`, `sqlite-vec.h`, `sqlite3.h`, `sqlite3ext.h`, `build.rs`, `src/`, a Makefile and the manifests. `cc -I. -fsyntax-only sqlite-vec.c` → `fatal error: 'sqlite-vec-diskann.c' file not found`. The 0.1.9 amalgamation has no such includes. The sparse index shows **0.1.9 newest stable, 0.1.10-alpha.4 newest overall, none yanked** — so v2 pins a crate frozen mid-rewrite, and **IVF, rescore and diskann are simply not in the published Rust crate**. If v2 ever wants IVF-style indexing, that is an upstream build dependency, not a `Cargo.toml` line.

### 15.7 Cross-check, and three facts §15.4–15.6 do not carry — plus a lane collision to own

**Collisions first, because it affects how much of §15.4–15.6 to trust.** §15.4, §15.5 and §15.6 were **not written by this thread.** A second Chalie session, in another of Dylan's threads, ran the same spike into the **same scratch directory** (`~/dev/chalie-lab/rust-spike-0a`) and wrote into this same file. Both sets of files are on disk and the mtimes sequence them: this thread's shell probes (`q4.sh`, `q5.sh`, `q5b.sh`, `q5c.sh`, logs `out/q4.log`, `q5.log`, `q5b.log`, `q5c.log`) at **18:24–18:47**; the other thread's Rust harness (`src/q4.rs` 13,883 B, `src/q5.rs` 14,142 B, logs `out/q4_vec_*.log`, `q4_fts_*.log`, `q5_copies.log`, `q5_haz.log`) at **23:16–23:47**. Neither thread knew about the other. Two consequences: the spike was paid for twice, and §15.4–15.6 should be read as **one thread's measurements, not two independent confirmations.** Where the two threads disagree, §15.5's methodology is the sounder one and its conclusion stands over this thread's (§15.8). Going forward: **one writer per file, and a spike directory named per thread.**

Three things this thread measured that the other thread did not, all against the same crate versions:

**(1) `->change()` through a migration's table closure emits invalid SQLite — the rebuild in §15.4 only happens through the `alter()` builder.** Same crate, different entry point. Written the way a migration closure reads —

```
db.schema()->table("tasks", |t| { t.add_column(..); t.drop_column(..); t.change("title", ..); })
```

it emitted three naive statements, `ALTER TABLE tasks ADD COLUMN …`, `ALTER TABLE tasks DROP COLUMN …`, and **`ALTER TABLE tasks CHANGE title TEXT NOT NULL DEFAULT ''`** → `near "CHANGE": syntax error`. `CHANGE` is MySQL grammar; SQLite has no such statement. So the §15.4 read-modify-write rebuild is a property of `schema().alter().table(…)->execute()`, **not** of `schema().table(…)`. v2's migrations must use the `alter()` builder form for any `change()` or `drop_column()`, or they will fail on the first one. Recorded here because §15.4's "the trap has no counterpart to port" is true of the rebuild path only.

**(2) `VACUUM INTO` cannot run inside a migration at all — under either signature.** Measured: under the transactional signature (`&mut AnyTransaction`) → `Err(Query error: cannot VACUUM from within a transaction)`; under the non-transactional signature (`&AnyConnection`, which the framework still wraps in a savepoint) → `Err(Query error: cannot VACUUM from within a savepoint)`. Decision 18's pre-DDL safe-keep is therefore **a separate connection opened by the migrator's caller, before it dispatches**, not a statement inside `up()`. That is a design constraint the plan did not previously carry.

**(3) Corroboration, with a caveat that indicts my own method.** Same harness, second connection opened with the plain pool so `Database::build()`'s `journal_mode(WAL)` could not mask the sidecars: `VACUUM INTO` → **520,192 B, no `-wal`, no `-shm`**, `integrity_check` `ok`, `journal_mode=delete`; identical byte size taken after forcing `journal_mode=DELETE` first, so the copy's shape does not depend on the source's journal mode. `migrations` table carried across, `tasks_vec` and its 5 shadow objects present and queryable in the copy. Two independent methods agreeing on `VACUUM INTO`'s output shape. **But:** all three of this thread's copies were taken **after an explicit `PRAGMA wal_checkpoint(TRUNCATE)`**, which is exactly the state §15.5 warns makes a plain `cp` look safe. This thread therefore **did not test freshness at all** and its "a plain `cp` was fine" line is worthless on that question — §15.5's finding that a `cp` taken mid-WAL gives `integrity_check` `ok` while silently dropping three committed transactions is the one to design against. My earlier claim that a foreign `-wal` replayed onto a restored file resurrects the dead database's frames was **wrong**, and §15.5's pairing test disproves it; WAL header validation ignores the mismatch. Repeating the retraction here so nobody finds the original version in the 08:08 message and not in the plan.

**Retention, sharpened rather than reversed.** Because the safe-keep cannot run inside the migration, it necessarily predates that migration's DDL — so **one** safe-keeps is sufficient to recover from "this migration broke it", which is Dylan's stated model and it holds. It is not sufficient for "we only noticed release N+3 had mangled the data", where the pre-DDL copy of migration N is already gone. That is the case for 2 rather than 1, and it is the only argument for reopening the number; sizes are in §12.27.

### 15.8 Housekeeping

- `rust/` stays plan-only. `git status --porcelain` → `?? rust/`, HEAD `cf9fa264`. No Rust code in the repo.
- Scratch cost: `rust-spike-0a/` **1.5 GB**, essentially all `target/debug/`; 15 `.sqlite` files, `vec0.dylib`. Two harnesses now share it (§15.7). Warm cache, reused across both. Deleted on your word.
- **Upstream moved again while the spike ran**: `origin/rc-1.4.0` is now **4** commits past base — 66 files, **+2,225 / −1,562**. Newest `54800b0a` (09:05 today) deletes `turn_handover_service.py` (193 lines) and adds `turn_compaction_service.py` (215) plus `abilities/thread_compaction.py` and `_turn_compaction_config.py`; `message_processor.py` +223, `provider_service.py` ±126; tests `test_turn_compaction.py` +552 against `test_turn_handover.py` −396; `docs/VOCABULARY.md` renames "history compactor" to "thread compaction" throughout, including the stored tool name. **Every hand-over/compaction section of this plan now describes deleted code.**
- **§12.25's policy-drift finding still holds against upstream.** `apply_seed()` at `origin/rc-1.4.0` is still `insert_or_ignore` per seeded row plus a delete-only reap pass, and its docstring still calls pass 1 "the source of truth". `54800b0a` touched `policy_manager.py` only to put `ThreadCompaction.NAME` in the `INTERNAL` frozenset. The live exposure on this machine is unchanged.

## 16. Answers of 5 Dec — decisions 19, 17, 20, 26, 4 closed, 12 and 13 deferred — and the branch that now carries the code

Dylan answered six in one message, ordered the spike purge, and set the commit rule for everything from here on. Recorded as given; the consequence of each is measured against `cf9fa264` unless stated otherwise.

| # | Answer | What it changes, measured |
|---|---|---|
| **19** | "Stays single user" | §12.14's fork disappears. Pass 1A's identity migration is a **one-row `users` table with no rotation surface**: no password-reset, no email verification, no per-principal columns. The existing shape is kept, not designed around — `vault_config CHECK (id = 1)`, `auth_sessions` carries no principal, and **zero** user columns across the 37 tables. The price is deferred, not avoided: if multi-user ever arrives it costs a principal column on 37 tables plus a backfill. |
| **17** | "As configs but they remain updatable via the brain dashboard" | **Config becomes the read path** — `TrustHosts`, the TLS context and the cookie `secure` flag stop reading live DB state per request. The Brain dashboard keeps the write path. This is the one answer in the batch that changes code shape rather than deleting scope: see §16.1. |
| **20** | "Delete" | Three objects do not get ported: `episodes_fts` (`backend/schema.sql:52`) and `episodes_vec` (`:309`) — zero reads **and** zero writes in production — and `lists_vec` (`:312`), written at `models/list.py:151` on every create and rename and never read anywhere. The initial migration therefore declares **2 FTS5 tables and 4 vec0 lanes, not 3 and 6**. Pass 8 loses one write path (the list `vec0_upsert`); pass 1A loses two `CREATE VIRTUAL TABLE` statements and the expander loses two `VecLane` registrations it never read back. Untouched by this: `file_index_fts`, which lives in `data/file_index.sqlite` and is created at runtime by `services/file_index_service.py:27-35`, and `example_embeddings`, which is a build artefact. Honest caveat kept from §12.19: "nobody reads it today" was the argument for *asking*, not for deleting — deletion is now a decision, not an inference. |
| **26** | "I changed my mind, we dont create the backup, users deal with that" | No backup or restore product in v2, no pinned per-release binary artifact, no restore tooling. A revert is the operator's problem. One distinction still needs his word — §16.2. |
| **4** | "Lose Swagger" | CLOSED. No out-of-band OpenAPI generation over the DTO structs, so the machine-readable catalogue the `Endpoint` base generates today simply goes away in v2. The RESTful wire contract (§7.4) stands; the Vue SPA's contract becomes hand-maintained types plus tests. Removes one task from pass 2. |
| **12** | "Later" | Deferred beyond v2: the desktop app keeps shipping the way v1 does today — ad-hoc signed, hardened runtime off, no updater, no notarisation. **Direct effect on the ladder: spike 1 loses half its purpose.** Its second half was "does `vec0` survive inside a signed, notarised `.app`" — after spike 0a there is nothing to `dlopen`, and after this there is no signature to validate against, so the library-validation question is gone twice over. Spike 1 reduces to the Tauri sidecar process model and the pidfile/health contract (decision 7, §12.9, §12.18). |
| **13** | "Later" | Windows and Linux are **v2.1**, not v2. Zero code paths and the five Unix-only assumptions stay Unix-only, and §12.13's real gate — filesystem layout — is deferred with them. |

### 16.1 Decision 17 is the only answer here that costs design work

`deployment_domain` and `ssl_enabled` are `settings` rows today for exactly one reason: the System page changes them and then restarts the process. "As configs" is the right Laravel shape, but Laravel-for-Rust resolves config at boot, so a dashboard `PUT` needs a named mechanism. Proposed, not yet built: a single persisted **config-override layer** — one row, or one JSON file under `data/` — loaded into config at boot; the Brain dashboard writes it and flushes the resolved in-memory config; host/TLS middleware read the resolved value only. Two things still open in it, and both are his:

1. Does changing `ssl_enabled` still require a restart, as it does today, or must v2 apply it live? Live TLS means rebinding the listener, which is a process-model question (decision 8) and a desktop question (decision 7).
2. Where does the override live if the database is the thing being migrated or restored — config file or DB row? Same question decision 27 was asking.

### 16.2 Decision 26 leaves one thing ambiguous, and it is not mine to resolve

"Users deal with that" plainly kills the *product*: no backups, no restore UI, no pinned binaries. It is not clear it also kills decision 18's **automatic pre-DDL file copy**, which is a different object — internal safety, not a feature. Spike 0a measured why that copy matters: a failing migration left the earlier migrations **applied and recorded**, `fail_nontx` left 1 row committed where `fail_tx` left 0, and nothing undoes the applied set. An in-place migration on one live file with no copy can therefore leave a permanently half-built schema with no Chalie-owned way back. **Working default until he says otherwise: the pre-DDL copy stays**, and decision 27 (its scope: main DB 1,486.6 MB, or all three DBs 13,261.9 MB) stays open alongside it. If 26 kills that copy too, then a failed v2 migration is unrecoverable by Chalie itself and 27 becomes moot.

### 16.3 The branch and the commit rule

New rule from Dylan: **after each completed task, commit and push to `rc-2.0.0`.** Cut from base `cf9fa264`; remote `origin` is `github.com/chalie-ai/chalie`. `rust-v2-port` was the working branch while `rust/` was plan-only; `rc-2.0.0` is now the branch the Rust code lands on, and `rust/` stops being plan-only with the first migration file.

Drift re-measured 5 Dec, and it moved again: `origin/rc-1.4.0` is now **7 commits** past base — newest `2539f69e` (the local scratchpad folder is gitignored, so its notes, logs and database copies can never be staged). The batch also adds the context-window ring and thread archiving (`fa8c6508`), cross-thread messaging (`eda619ad`), thread compaction replacing turn hand-over (`54800b0a`), the 10-retry / ~17-minute provider backoff (`2b4d7f27`, §12.26), the bounded mid-turn hand-over (`28fb4838`) and the read-aloud player row (`912e29a3`). Everything in this plan describing hand-over and compaction still describes deleted code.

### 16.4 Housekeeping, measured

- **Spike scratch purged on his word.** `~/dev/chalie-lab/rust-spike-0a` deleted: `~/dev/chalie-lab` went **1.8 GB → 241 MB**, and free space on the mini went **53 GiB → 55 GiB**. The spike's findings live in §15; the harness is gone, so §15's numbers are now citations, not locally reproducible.
- `~/.chalie/app/data/code_agent_workspace` is 784 KB and was left alone.
- §10's heading and §10.1's preamble both said "twenty-four"; the ledger has been at 27 since §14. Corrected.
- The `*:8462` MCP exposure (decision 21, §12.25) is **still unaddressed** and was not part of this batch.

### 16.5 Pass 1A opens — what the first commits must contain

With 18 locked and spike 0a closed, the first code under `rust/` is the project skeleton and the initial migration. Ordered by what gates what:

1. **`rust-toolchain.toml` pinning ≥1.99.** Measured 5 Dec: `cargo 1.96.0` / `rustc 1.96.0`, and `rustup toolchain list` shows only `stable-aarch64-apple-darwin`. `laravel-rust 0.2.0` and its 21 sub-crates declare `rust-version = 1.99`, so cargo refuses the build outright (§15.6). Either a 1.99 toolchain is installed or every build carries `--ignore-rust-version`. This has to land with the first file, not after it.
2. **The gate before the code.** `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`. §12.17 measured 42,013 lines of Python tests and **zero** machine-enforced gates; the Rust side should not inherit that.
3. **Initial migration.** 37 real tables from `backend/schema.sql`, plus the **2 live FTS5** (`data_graph_fts:722`, `memory_graph_fts:746`) and **4 live vec0 lanes** (`scheduled_items_vec:311`, `data_graph_key_vec:728`, `data_graph_value_vec:729`, `memory_map_cues_vec:771`) — decision 20 removed the other three. Integer PKs preserved on every table a companion keys off; explicit `rowid` on the TEXT-keyed ones, because it is the join key no column carries (§12.19 fact 3).
4. **Seeders, in the Laravel shape.** Versioned, and able to re-tighten an existing row — the property `PolicyManager.apply_seed()` never had (§12.25). Policy rows minus the deleted lanes, plus `settings` defaults. Decision 25 (auth'd ingress, loopback by default) is a runtime contract, not a seeder blocker, and stays queued.
5. **No triggers in the migration.** `grep -c 'CREATE TRIGGER' backend/schema.sql` returns zero; FTS/vector sync is application code. Adding triggers in v2 would be a silent behaviour change, so it stays a deliberate decision.

Two build-shape facts from spike 0a bind the migration as written: virtual tables (`fts5`, `vec0`) *were* created inside the migration transaction cleanly, so the earlier "must run outside a transaction" claim is withdrawn (§15.2, §15.7); and any later column change must use the `schema().alter().table()` builder form, because `change()` inside a table closure emits MySQL `ALTER TABLE … CHANGE` and fails with a syntax error (§15.7).
