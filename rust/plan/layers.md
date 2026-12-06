SOURCE: monolith §2.4 138-209, moved verbatim from python-surface.md, which now carries a pointer. Dylan, 2 Dec: the payoff is typing discipline, the ORM and concurrency.
LOAD-WITH: python-surface.md (backend size, §2.1 database today, §2.3 dependencies), framework-fit.md (§3 substitution map), corrections.md, upstream-drift.md, runtime.md (the turn-loop caveats on "the ORM dies completely"), channels-media.md (long-lived I/O loops)


## §2.4 The three layers to lose — measured so the deletion is auditable

Dylan, 2 Dec 2026: the payoff is **typing discipline, the ORM, and concurrency** — all three currently self-owned.

### (a) mypy strict mode — the whole apparatus goes
| | |
|---|---|
| `mypy==2.4.0`, pinned exactly in `backend/pyproject.toml` | "a range lets a fresh install fail the gate on unchanged code" |
| `[tool.mypy] strict = true`, plus `strict_bytes = true` | "Global strict mode, no exceptions… deliberately no relax/override block" |
| `tests/test_static_typing_gate.py` | a test whose only job is to enforce the bar and **ban `# type: ignore` and explicit `Any`** |
| `tests/test_ability_returns_tool_result.py` | enforces the `ToolResult` return type across the abilities package |
| `backend/stubs/flask_restx/__init__.pyi` | 27 hand-written stub lines because flask_restx ships no `py.typed` |
| 5,306 `def` lines, **4,693 with a return annotation** | 88% of every signature |
| 2,916 lowercase generics, 1,081 `\| None`, 150 `Optional[` | the annotation surface |
| **1,374 `cast()` and 633 `isinstance()`** | ~2,000 sites asserting a type the compiler could not see |
| **0 `type: ignore`, 2 `Any`** | the gates work; the discipline is already total |
| 445 files import `typing` | |
- Rust does not improve on this — it makes it **unwriteable**: gate tests, stubs folder, mypy pin, 4,693 annotations and ~2,000 cast/isinstance sites become compiler-handled noise. Cleanest deletion in the port: nothing about the product changes.

### (b) The custom ORM and hand-rolled SQL
| | |
|---|---|
| `models/model.py` | 221 lines — active-record base class |
| `models/query.py` | 266 lines — query builder |
| `models/serializable.py` | 43 lines |
| `services/database.py` | the gateway: connection, sqlite-vec load, locks |
| ~40 model modules under `models/` | transliterate to `#[model]` structs |
| **500 raw SQL statements**, **669 `execute`/`executemany` calls**, **1,018 references to `sqlite3`**, across **121 files** | outside `migrations/` and `schema.sql` |
- ~**530 lines of ORM core** plus **500 hand-written statements**; Eloquent + `query!` replaces the lot, and relationships become typed (`HasMany<Post>`, `BelongsToMany<Role, Membership>`, `HasOne<Option<Profile>>`), with an unloaded relation panicking rather than silently querying — N+1 structurally impossible.
- Honest limit: **`db::query!` does not validate SQL text against the live schema at compile time.** Only model column descriptors and `create!`/`update!`/`row!`/`joined!` are compile-checked. The win is migrating *away from* raw SQL, not wrapping it.
- Some of the 500 stays raw: the FTS5 `MATCH`, the `vec0` KNN, the `INSERT-SELECT` copy machinery. Budget roughly a third staying raw.
- Do not apply "the ORM dies completely" blindly: `finish()` in the turn loop is a conditional UPDATE (§12.16 below).

### (c) Threads, locks and the hand-rolled queue
| Own infrastructure Laravel supplies | LOC |
|---|---|
| `cron/base.py` + four job modules — poller and firing loop | 591 |
| `services/turn_execution_service.py` — turn orchestration | 412 |
| `services/write_queue_service.py` — serialised write lane | 264 |
| `consumer.py` — thread-per-worker with `_thread_excepthook` | 125 |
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
- Laravel's answer: **queues** for retryable dispatched work (`#[job]`, `queue::batch`, `queue::chain`, retries, backoff, `failed_jobs`, `queue::fake()`); **the scheduler** for time (`#[schedule::tasks]`, replaces `cron/base.py` outright); **tasks** for in-process concurrency (`task::try_join!`, `task::map`, `task::timeout` — context- and span-carrying, unlike `tokio::spawn`); **workflows** for durable long-running state (`run.step`, `run.sleep`, `run.wait_for`).
- `_thread_excepthook` and every `try/except` guarding a worker thread die with this: a failed job lands in `failed_jobs` and is re-runnable by command.
- Limits, from the framework's own docs: **not all 52 locks die** — `Send`/`Sync` erase the race class, but genuinely shared mutable state still needs `Mutex`/`RwLock`/`watch`; what disappears is remembering to lock, and the 77 manual start/join lifecycles.
- **Long-lived I/O loops are not queue jobs**: the browser CDP reader thread, the Home Assistant websocket handler and the Telegram long-poll loop are persistent connections → Tokio tasks, plus **ticks** (`ticks.every(…)`) where they need a beat. `task::background` is explicitly *not* a queue substitute — no retries, lost on an unclean exit.
- **`message_queue`'s lane serialisation is domain, not plumbing** — Laravel gives priorities, delays and batches, not per-conversation ordering. The lane logic survives as job middleware or a claimed lock; it does not come free.

