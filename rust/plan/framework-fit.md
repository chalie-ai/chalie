# Framework fit — does Laravel for Rust own this?
LOAD-WHEN: judging whether the framework covers a subsystem; sizing any pass beyond schema/routes; re-opening §4 on the engine.
RELATED: python-surface.md, database.md, spike-0a.md, security-mcp.md, config-identity.md, decisions.md, corrections.md
SOURCE: §3 210-253 · §9 489-503 · §11 560-596 · §12 intro 597-602 · §12.1 603-614 · §12.12 811-846

## Rule one, and its measured reach
- Rule one: use the Laravel way where one exists. It applies to about **10%** of this scope (§12.12).
- Of **10,725 lines** in the provider + local-AI scope (local AI 2,708 + provider layer 8,017 incl. the vault), the framework has a native surface for **~1,000-1,200**.
- Expectation for those layers: **line count will not be dramatically lower** — loses the threads, far more testable, does not lose the code. The deletions that are real are §2.4's (mypy, ORM, home-grown queue) → python-surface.md.

## §3 Substitution map
| Today (Python / custom) | Laravel for Rust built-in | Verdict |
|---|---|---|
| Flask + Flask-RESTX + uvicorn | Axum/Tokio substrate, `src/routes/*.rs`, `route!`/`resource!` | Replace |
| `Endpoint`/`Action` route-generating classes | route files + handler fn identity; routes keyed by handler → renames compiler-propagated | Replace |
| pydantic request DTOs | `Valid<T>`, `#[derive(Validate)]`, `request.validate::<T>()`; `#[laravel::input(fills = Model)]` merges DTO with the mass-assignment whitelist; `Sometimes<T>` = partial update | Replace |
| pydantic response DTOs | `Serialize` on returned struct; models serialise directly | Replace |
| `require_auth` decorator | route middleware group + `Auth<User>` / `Authenticated<User>` extractors | Replace |
| `cookie_only_methods` guard | middleware on specific routes, or `without_middleware` | Replace |
| Uniform JSON error envelope | `#[derive(Status)] #[status(409)]`, `errors.status::<T>(code)`, per-type `.render(..)` | Replace with a render shim |
| `auth_sessions` table + `MemoryStore` fallback | `laravel::session::table!()` + database session driver | Replace |
| `werkzeug.security.generate_password_hash` | `Hash::check`, argon2id/bcrypt | Replace |
| `cryptography` column encryption | `encrypt()`/`decrypt()`, typed `Encrypted<T>` model column | Partial — see → database.md §6.4 |
| `LOGIN_RATE_LIMIT` hand-counted counter | `rate_limit::attempt("login", Limit::…)`, also usable as job middleware | Replace |
| Flask-CORS + `deployment_domain` lookup | `src/config/cors.rs`, `HandleCors` global | Replace |
| `after_request` security headers | `SecurityHeaders` global (ships `X-Frame-Options: SAMEORIGIN`, `X-Content-Type-Options: nosniff`) | Replace |
| Trusted-proxy handling | `TrustProxies` + `TrustHosts` globals (on in production) | Replace |
| `backend/schema.sql` + `VersionedDatabaseService` | `database/migrations/*.rs` compiled into the binary, `laravel migrate` | **Replace — pass 1** |
| `migrations/runner.py` + `schema_migrations` ledger | Laravel's own `migrations` table, tracked by filename | **Replace — pass 1** |
| Hand-written page/limit pagination + `max_limit = 100` | `paginate` / `simple_paginate` / `cursor_paginate`, `with_query_string()` | Replace |
| `models/model.py` + `models/query.py` + `models/serializable.py` + 500 hand-written SQL statements | Eloquent `#[model]`, typed `HasMany`/`BelongsTo`/`BelongsToMany`, `query!`, `create!`/`update!`/`row!`, ambient `db::transaction` | **Replace — headline win**; caveat: `query!` does not compile-check SQL text; ~a third of the 500 stay raw |
| mypy 2.4.0 `--strict` + `strict_bytes`, `test_static_typing_gate.py`, `test_ability_returns_tool_result.py`, `stubs/flask_restx/*.pyi`, 4,693 return annotations, 1,374 `cast()`, 633 `isinstance()` | Rust's type system; `Valid<T>`/`#[derive(Validate)]` for wire input; enums for discriminated unions | **Delete outright — the cleanest deletion in the port** |
| Background worker threads, `consumer.py`, `workers/`, `_thread_excepthook` | `laravel queue:work`, `#[job]` with `tries`/`backoff`/`timeout`/`failed`, `queue::batch`, `queue::chain`, `queue::fake()`, `failed_jobs`, `queue:retry` | **Replace — headline win** |
| `threading.Thread` in 84 files, 52 locks, 77 start/join pairs, 10 `ThreadPoolExecutor` | `task::try_join!` / `task::map` / `task::timeout` / `task::spawn_blocking` — context- and span-preserving, unlike `tokio::spawn`; ticks for in-process beats; `Send`/`Sync` kills the race class | Replace — **but persistent I/O loops become tasks/ticks, not jobs** |
| `services/message_queue_service.py` + `models/message_queue.py` (dispatch half only) | `queue::bulk`, `dispatch()`, `.delay(..)`, `attempt.release(delay)` | Replace dispatch half. **Lane serialisation stays ours** — Laravel gives priority and delay, not per-conversation ordering |
| `turn_execution_service.py` (412 lines of orchestration) | `laravel::workflow` — `run.step`, `run.sleep`, `run.wait_for`, durable replay, `workflow:recover` | Strong candidate, **unverified** whether a turn fits deterministic replay; investigate before pass 5 |
| `cron/` poller + `scheduled_items` firing loop | `#[schedule::tasks]` + `schedule:run` cron line | Partial — caveat in → database.md §6.5 |
| `services/websocket` broker + `flask-sock` | Broadcasting + Reverb (`#[event(broadcast(...))]`, channel auth in `src/routes/channels.rs`, Inertia live props) | Replace for fan-out; **not** for `/ws/browser` → api.md §7.6 |
| `sqlite-vec` + six `vec0` companion tables | **No native substitute on SQLite** — `table.vector()` needs pgvector or MariaDB 11.7+ | **Keep** — §4 option B; we write `vec0` DDL + KNN as raw SQL |
| FTS5 virtual tables + `SearchExpanderService` `indexed_at` cursors | **No native substitute on SQLite** — `full_text()` and `db::search()` are Postgres/MySQL/MariaDB only | **Keep** — §4 option B. The one place rule 1 cannot apply: on SQLite there is no Laravel way |
| In-house caches / `MemoryStore` | `laravel::cache`, `cache::tables!()`, Redis store | Replace — store choice is load-bearing for locks, debounce, `queue:restart` |
| `requests` / `httpx` | Laravel HTTP client | Replace for our own calls |
| Feature switches / debug flags | `laravel::feature::table!()` | Replace (later) |
| `logging` + correlation ids | `laravel::log`, structured logging, `tracing` spans across queue/workflow/task boundaries | Replace |
| `console` argparse wrappers | `#[command("name:here")]` async fns, clap-derived CLI from parameter types, doc comments → `--help`, typed exit codes | Replace |
| Sentry-ish error reporting | `laravel::report(e)`, 5xx-vs-4xx distinction, error events | Replace |
| `PyYAML`/`vobject`/`icalendar`/`caldav`/`imapclient`/`feedparser`/`trafilatura`/`pdfplumber`/`python-docx`/`python-pptx`/`rapidocr`/`kokoro-onnx`/`moonshine`/`onnxruntime`/`tokenizers`/`huggingface-hub`/`numpy` | **No equivalent** | Keep as Rust crates, or same binaries driven through `laravel::process` |
| `anthropic` / `openai` / `google-genai` SDKs | No first-class crate; build on Laravel's HTTP client or community crates | Keep as our own layer |
- **Deliberately not Laravel's:** vault sealed/unlocked lifecycle, `message_queue` lane serialisation, ability registry, tool policy, memory decay — domain, not plumbing.

## §11 Where the reference material lives
- **PRIMARY (installed 5 Dec): the docs bundled inside the pinned crate.** `laravel-rust-0.2.0` ships its own complete Markdown corpus at `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/laravel-rust-0.2.0/docs` — **69 guides, 1.8 MB**, code blocks intact, guaranteed to match the `=0.2.0` pin. Resolve from the app with `sh .agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh` (needs cargo on PATH). Entry point `<docs>/documentation.md`. The crate root also carries `UPGRADE.md` — per-minor-version API changes; 0.2 may break 0.1, Cargo pins minors as incompatible.
- **Agent skills bundle, installed in the app**: `rust/.agents/skills/` — 7 skills, 52 KB — plus `rust/AGENTS.md` and `rust/CLAUDE.md` (`@AGENTS.md`). This is the framework's own intended mechanism: the skills are *pointers* that resolve the installed docs at runtime, so a 0.1-vintage skill still reads 0.2.0 guides. Skill prose is 0.1-vintage → treat its API examples as leads to verify against `<docs>`, not as the contract. `inertia-frontend` does not apply (decision 10). **Local-only, never committed:** committed once at `b0923821`, untracked at `187c1f68` on Dylan's instruction; root `.gitignore` now ignores `AGENTS.md` and `.agents/`. Consequence to remember: these exist only in this worktree, so a new worktree or clone needs them re-copied by hand before agents can use them.
- **SECONDARY**: the web mirror `~/notes/laravel-rust/raw/` — 65 files, **64 valid pages**; live twin per page at `https://laravel.com/rust/docs/<slug>.md`. The crate corpus has 5 pages the mirror never had: `documentation.md`, `head.md`, `installation.md`, `search.md`, `upgrade.md`. (The earlier "no migration/upgrade page exists" note used the wrong slug — `upgrades` 404s, `upgrade` exists.)
| File | Scope |
|---|---|
| `01-core-http.md` | structure, lifecycle, handlers, middleware, requests, responses, validation, errors |
| `02-data-console.md` | routing, database, queries, models, relationships, migrations, schema, factories, seeding, pagination, console, processes |
| `03-auth-security.md` | auth, authorization, social login, passwords, verification, session, cookies, CSRF |
| `04-messaging-cache-storage.md` | cache, redis, filesystem, events, notifications, mail, sms, slack |
| `05-foundation-internals.md` | configuration, container, context, logging, tracing |
| `06-views-testing-ops.md` | templates, views, testing, Reverb server ops |
| `07-services-ops.md` | http-client, rate limiting, encryption, hashing, time, deployment |
| `async.md` | queues, workflows, tasks and ticks, scheduling, broadcasting, Inertia |
- **Gaps, re-checked against the 69-page crate corpus (5 Dec):** an index page now exists (`documentation.md`), as does `search.md`. Still absent: no 2FA page; no API-token/Sanctum equivalent; no route-level WebSocket upgrade API; no OpenAPI generation (decision 4 accepts this). **No SQLite extension-loading API of any kind** — no `load_extension`, no `sqlite-vec`, no `CREATE VIRTUAL TABLE` anywhere in the 69 pages. That gap is real and is answered outside the framework: spike 0a's static link via `sqlite3_auto_extension` → spike-0a.md.
- **Search/vectors on SQLite — docs and code disagree; the code wins.** `docs/search.md:92` states "The `database` engine searches PostgreSQL, MySQL, MariaDB, and SQLite directly", and the search crate's own `Cargo.toml` builds with `database-sqlite`. But the 0.2.0 code refuses SQLite on both sides: `full-text search runs only on PostgreSQL and MySQL, not SQLite` (`laravel-rust-database-0.2.0/src/db/builder/compile.rs:1069`) and `full-text indexes run on PostgreSQL, MySQL, and MariaDB, not SQLite` (`…/src/db/schema/compile.rs:569` — `table.full_text()` will not emit on SQLite). Vectors are separately limited — `search.md:575`: the embedding column is "supported on PostgreSQL with pgvector and MariaDB 11.7+". **Verdict unchanged: search and vectors are a Chalie-owned repository over FTS5 + `vec0`, hand-written SQL through the framework's connection.** Do not re-open this on the strength of `search.md`.
- Our own audits: `~/notes/chalie-port/` — **nine files, 448,611 bytes (438 KB)** as of 3 Dec 19:10, no audits still running.
| Audit file | Scope / status |
|---|---|
| `10-desktop-tauri.md` | Tauri 2 macOS app, every file, Rust shell module by module, packaging/signing/release → desktop.md |
| `11-frontend-vue.md` | complete, 77 KB, 857 lines, 10 sections; §10 self-audit: six earlier figures did not reproduce, three new gaps (15-17); corrections applied in §12.20 → frontend.md |
| `12-realtime.md` | every WS route, every push site, every client poll, every persistent outbound socket, single-process pinning → api.md |
| `13-agent-runtime.md` | sections 1-4 only, 29 KB, stopped 20:42 on 2 Dec — ability registry, capabilities, tool contracts, skills deletion; rest is `13b` |
| `14-channels-media-providers.md` | complete, 74 KB — everything that talks to the world, local-AI stack, provider layer behind §12.10 |
| `15-ops-build-crosscutting.md` | sections 1-4, 61 KB, died 07:22 on 3 Dec — boot, config/secrets, instance/identity, tests/CI. **§5 packaging/install/upgrade never written**: §12.15's versioned-database findings came from reading `backend/services/versioned_database_service.py` directly. Packaging, install, upgrade, backup are **audit-unsourced** in this plan |
| `13b-agent-runtime-core.md` | §1 turn loop complete, 21 KB, 07:22 on 3 Dec; delegation, cron poller, memory still unwritten → python-surface.md |
| `17-memory-brain.md` | complete, 51 KB, 379 lines, 3 sections — FTS5/`vec0` inventory with verbatim DDL, write path companion by companion, index-sync/self-heal contract; fed §12.19 and §12.23; includes a §3.8 citation correction against its own §2 |
| `18-mcp.md` | complete, 75 KB, 504 lines, 8 sections; addendum reverses its own §5(d) after comparing the seed file to the live `policy` table; fed §12.22 → security-mcp.md |
- Two audits died mid-run and were re-scoped narrower — narrow scopes finish. Each appends after every section; must verify its own byte count before reporting done. **Dispatch capped at one or two concurrent agents** per Dylan's correction on 3 Dec: the wide fan-outs were the ones crashing.

## §9 Known hazards carried forward
- Crate is **laravel-rust v0.1**; features behind optional Cargo flags; no page calls itself beta, but 0.x plus "Inertia client 3.11 or later" is the maturity signal.
- **The most serious find of that pass — sqlite-vec on SQLx is undocumented.** The framework's database layer is built on **SQLx** (`database.md` line 38). Across the full 65-page corpus: **no mention of `load_extension`, of `sqlite-vec`, or of `CREATE VIRTUAL TABLE`**. The SQLite connection URL exposes only `mode`, `journal_mode`, `synchronous`, `busy_timeout`.
- Chalie's `migrations/connection.py` is explicit this is not optional: a bare SQLite connection fails with `"no such module: vec0"` on any `ALTER TABLE … DROP COLUMN` that re-parses triggers, and on any statement touching a `*_vec` table — so the extension must be loaded **for schema DDL, not just for vector queries**.
- Under option B the `vec0` half of §4 rests on an undocumented capability. Three possible shapes, **none verified at the time**: raw SQLx connection via `acquire` loading the extension there; vec tables over a separate non-Laravel pool; or shelling out via `laravel::process` (non-starter for KNN inside transactions). Spike required before pass 8 is trusted; a live reason to reopen §4. **Now answered → spike-0a.md.**
- Packaging tail: `vec0` is a C extension, so a `.dylib`/`.so` per platform must ship and be loadable at runtime — new for a product that today pip-installs `sqlite-vec`.
- Migrations embedded at compile time; `build.rs` watch or silent skips. A missing `mod` line in `src/lib.rs` silently skips the file **and every attribute in it**, no warning.
- `task::background` is not a queue substitute — no retries, lost on an unclean exit.
- Cache-store choice is load-bearing: scheduler overlap locks, `on_one_runner`, debounce, `queue:restart`/`pause` all need a shared store; the default memory store cannot coordinate across separate `schedule:run` processes.
- Redis queue: use a Redis database separate from the cache; no key prefixing, so separate apps need separate servers.
- Jobs: options are compile-time attributes that retroactively govern jobs already queued after a deploy. Renaming a job or workflow struct orphans in-flight work unless `name = "…"` is pinned. Missing model rows silently **delete** the job unless `fail_when_missing_models`.
- Workflows: never the memory store in production; pin `name`; steps must be idempotent; a wait token is not a secret.
- Broadcasting: registering a channel is not authentication — a callback returning `true` lets guests subscribe; extracting `Authenticated<User>` 403s guests automatically.
- Views: template route names are handler module paths rustc cannot check — docs carry an explicit warning to cover views with HTTP tests.

## §12 Gap register — why it exists, and §12.1 size check
- Coverage grep over §0-§11 as written at 15:56 returned **zero** hits for `tauri`, `desktop`, `sidecar`, `dmg`, `signing`, `vue`, `vision`, `streaming`, `imessage`, `skill`. Thin-to-absent: `websocket`, `provider`, `channel`.
- Everything specced so far was the database and the HTTP API. **The unspecced surface is everything that is neither HTTP nor SQL — and it is most of the product.** §12 is the correction, in size order.
| Area | Measured size | Plan coverage before §12 |
|---|---|---|
| Agent runtime (abilities, capabilities, contracts, configs, tools, ACT loop, MCP in, services) | **~213 files / ~52,000 lines** of 70,348 | one line in pass 7, plus pass 5 for the queue side |
| The outer edge (message surfaces, media, local AI, providers, wrappers, clock, snapshot) | **187 files / 30,476 lines — 43% of the backend** | scattered, no owner |
| Frontend (three Vue workspaces) | interface **31,375**, brain **5,717**, shared **2,403**, desktop shell 1,024 | §7.6 mentions Inertia conditionally; nothing else |
| Realtime | 2 WS routes, **25** `Websocket.broadcast` sites, **14** `mp.push_websocket` sites, **8** client timers, **10** persistent outbound loops | §7.6 — directionally right, materially incomplete |
| Desktop app | **54 files / 9,389 lines**, of which **2,090 lines of hand-written Rust** in `desktop/src-tauri/src` | **absent entirely** |
- **Do not add the 52,000 and the 30,476 together** — both audits count `services/`; they overlap; a de-duplicated union is not computed yet.

## §12.12 The framework-fit ledger
- Source: `~/notes/chalie-port/14-channels-media-providers.md` §4 — grades every subsystem against the docs corpus instead of assuming the framework wins. Verdicts **ADOPT / PARTIAL / NONE**, each with the doc slug and line that proves it.
**ADOPT — delete the Python:**
| Chalie today | Laravel surface |
|---|---|
| `SocketAbort` (89) + the `provider-stop-<turn>` poller — socket shutdown under TLS | `task::select!` cancels the loser (`tasks.md:44-60`); the whole 105-line abort subsystem becomes a framework feature |
| Subprocess providers: Codex CLI 416, iMessage `osascript` 252, `chrome-headless-shell` | `processes.md` — stdio + exit codes, enforced timeouts, kills the child group on cancel, `.timeout()/.idle_timeout()/.forever()`, `stop(grace)`, `process::fake()` for tests. Near-exact, including the fake |
| Five concurrent vision probes via `ThreadPoolExecutor` | `task::try_join!`, `stream::buffered(limit)` |
| `threading.Thread` for TTS synth, model preload, MCP heartbeat, watchdog | `task::background` (graceful-shutdown aware), `task::spawn_blocking` for CPU work |
| Hand-rolled cron 1,981 LOC + the voice-synthesis retry loop | `#[job(backoff=…, timeout=…, retry_for=…, max_errors=…)]`, `failed_jobs`, the `failed` hook, scheduling, batches — **the single biggest deletion in the port, and the one place the framework is strictly better than the Python** |
| `ProviderCacheService` (182) and class-level TTL dicts | `cache::remember(key, 10.minutes(), …)`, memory/database/redis/failover stores |
| `wrapper_rate_limiter.py` | `Throttle::per_minute(60).bucket(…)`, counters in the cache store |
| 16 provider test files using `monkeypatch`/`MagicMock` across 71 test files | `client::fake()` and `process::fake()` — fakes at the HTTP and process boundary instead of monkeypatched SDKs; the port genuinely gets something for free |
| **Nothing** — feature flags do not exist in the backend (zero grep hits) | `#[flag]`, DB-backed per-user state, compile-time name checking. Adopt for the migration itself: ship Rust subsystems behind flags while Python and Rust coexist. Nothing to port, everything to gate |
**PARTIAL:** HTTP transport (native, but vendor wire translation and error taxonomy are not) · timeouts (native — Chalie's current behaviour is deliberately "wait forever", so set it consciously) · retries (see trap 1) · typed errors (`errors.md` covers most; `ContextLimit` does not) · the vault (`crypt` keys off `APP_KEY`; Chalie derives from **the user's password** with a wrapped-DEK backup so a reinstall can reopen an existing vault — stays a hand-written `ring` component; layering `crypt` on top is fine, replacing it is not) · hashed bearer tokens (bcrypt only, wrong cost for high-entropy random tokens) · provider config (models + a settings table — **provider rows are domain data the user edits at runtime, not `config()`**) · broadcast frames (fine for turn events, useless for the browser hand-off).
**NONE — a crate problem, no framework opinion at all:** ONNX inference, zero corpus hits · audio DSP, phoneme and chunk policy, English normalisation, hallucination collapse (~1,600 lines) · OCR · MCP, zero corpus hits, 1,957 lines → security-mcp.md · Telegram and iMessage as transports (`notifications.md` ships email, SMS, Slack and "custom channels such as Discord"; no Telegram or iMessage driver, and the long-poll inbound loop has no framework home) · token counting — **and none needed**: keep the reactive provider-reported gate, it beats an estimate · prompt caching, it is a field in a JSON body.
**NONE for this deployment:** `queries.md:513-547` does ship `db::vector`, `similar_to`, `cosine_distance` — but `:516` states vector queries run on **PostgreSQL with pgvector** and **MariaDB 11.7+**. Chalie is a single-file SQLite app, so the native vector path is unavailable: the same wall §4 hit from the other side. Keep `sqlite-vec` through a raw-connection escape hatch, or change the engine — and changing the engine is a product decision, not a porting one.
**Three traps where the framework actively hurts:**

1. **The HTTP client's retry will double-send completions.** `.retry(3, Backoff::exponential(100.ms))` is a good feature, but `http-client.md:407`: *"Retrying resends the same HTTP request. Only retry idempotent operations or requests protected by an idempotency key."* An LLM completion is neither — which is why both Python SDKs are constructed with `max_retries = 0`. Adopt the client, leave `retry` off for chat sends, put the backoff at the turn level → keeps today's semantics and gains `Retry-After` awareness, which Chalie currently has for Telegram only.
2. **Cancellation does not fix local inference.** `tasks.md:216`: *"Once a blocking closure starts running, it cannot be cancelled mid-flight; wrapping its handle in `task::timeout` stops waiting for the output, but the closure itself still runs to completion."* A `spawn_blocking` embedding or Moonshine run behaves exactly like today's `_stt_lock` + `future.result()`. The provider-abort story improves in Rust; **the local-inference abort story does not improve at all.**
3. **Concurrency defaults will OOM the model runtime.** `embedding_service.py:205-238` exists specifically to *serialise* inference — measured 3,482 MiB versus 773 MiB steady state, 500 MB+ per concurrent `session.run()`. Queues and `buffered(limit)` default to "as much as possible". Any port moving embedding generation onto a normal queue without pinning it to one worker re-introduces a bug fixed years ago. Single-worker queue or `Semaphore(1)`, deliberately.
