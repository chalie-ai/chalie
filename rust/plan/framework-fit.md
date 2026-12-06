# Framework fit — does Laravel for Rust own this?
LOAD-WHEN: judging whether the framework covers a subsystem; sizing any pass beyond schema/routes; re-opening §4 on the engine.
RELATED: python-surface.md, database.md, spike-0a.md, security-mcp.md, config-identity.md, decisions.md, corrections.md
SOURCE: §3 210-253 only. What this file used to carry elsewhere: §9 489-503 → framework-hazards.md · §11 560-596 → framework-docs.md · §12 intro 597-602 + §12.1 603-614 + §12.12 811-846 → gap-register.md
RELATED (now): framework-docs.md, framework-hazards.md, gap-register.md

## Rule one, and its measured reach
- Rule one, **as corrected by Dylan 6 Dec**: a **preference order** — **framework first, third-party crate second, Chalie-written code third**. Verbatim: "I never said only framework native stuff ... if the framework doesn't have a specific library, we need to import it and a library doesn't exist then we have to build it. It's not that hard: framework first preference, library second preference, and build code is the third preference." **Nothing in this plan may reject a crate on the grounds that it is not framework-native.** Decision 22's `rmcp` was therefore never an "exception to rule 1" → decisions-15-28.md #22.
- The measured reach of the *framework* tier is about **10%** of this scope (§12.12) — so the crate tier is where most of the remaining non-portable surface lands, and "no native substitute" is a reason to pick a crate, not a reason to hand-roll.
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

## Pointers — what this chunk no longer holds
| section | now in |
|---|---|
| §11 where the reference material lives — crate-doc corpus, agent skills, web mirror, the nine audit notes | framework-docs.md |
| §9 known hazards carried forward | framework-hazards.md |
| §12 gap register, §12.1 size check, §12.12 the framework-fit ledger | gap-register.md |
