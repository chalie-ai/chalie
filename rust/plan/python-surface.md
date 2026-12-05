# Python surface — what is measured there, what dies, what stays ours
LOAD-WHEN: porting or sizing anything that is not the schema, the HTTP routes, the desktop shell or the search layer: services, models, agent runtime, provider layer, turn loop, tests.
RELATED: framework-fit.md (does Laravel own it?), memory-search.md, security-mcp.md, config-identity.md, ladder.md, corrections.md
SOURCE: §2 91-119, §2.3-2.4 138-209, §12.5 689-718, §12.10 756-784, §12.16 939-964, §12.17 965-1004, §12.26 1198-1214

## Backend size at `cf9fa264`
- Whole backend: **766 Python files / 70,348 lines** excluding `tests/` (§2). First-party count in §12.17 is **545 files / 70,348 LOC** — same LOC, different file denominator.

## §2.1 Database today — the thing being dropped (schema truth; the Rust side of it is → database.md)
- Shape lives in `backend/schema.sql` (826 lines), applied by `services/versioned_database_service.py`.
- Every release opens a **new SQLite file** `data/chalie-<version>.sqlite`, builds it from `schema.sql`, then copies the previous release's tables forward one autocommit `INSERT-SELECT` at a time; an existing file is never altered in place — no `ALTER`, no `DROP`.
- A table SQLite cannot read costs only itself: logged, recorded in `database_lineage.failed_tables`, copy continues.
- One-time **data** migrations run separately via `migrations/runner.py` against a `schema_migrations` ledger inside the database, each self-checking with `needed(conn)` before `apply(db_path)`; **24** shipped data-migration modules (`migration_002_…` → `migration_026_threads_archived.py`).
- **37 real tables + 9 virtual tables.**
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
- Conventions the current schema encodes that a migration must undo or convert: JSONB→`TEXT`, `TEXT[]`→`TEXT` (JSON array), `TIMESTAMPTZ`→`TEXT` ISO-8601, UUIDs generated application-side into `TEXT`, vectors in **companion `vec0` tables joined by rowid**, booleans as `INTEGER`, soft deletes as `deleted_at`/`removed_at`/`tombstoned_at` `TEXT`.

## §2.3 Dependencies
- **62** direct PyPI dependencies, most because Python's standard library has nothing; the substitution map in framework-fit.md is the working list.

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

## §12.5 Agent runtime — ~52,000 lines with almost no Laravel shape
| Tree | Files | Lines |
|---|---|---|
| `abilities/` | 68 | 13,690 — 55 concrete abilities + 13 framework modules |
| `services/` | 125 | 22,674 (≈11,000 turn, provider, dispatch, memory, MCP, policy) |
| `capabilities/` | 24 | 5,419 — five plugins: mail 2,881, ubiquiti 697, telegram 591, home 563, imessage 252 |
| `contracts/` | 51 | 3,278 — the **tool** DTO layer, not HTTP DTOs |
| `configs/` | 25 | 1,671 — channel prompt configs + 9 enums |
| `controllers/message_processor.py` | 1 | **1,627 — the ACT loop** |
| `mcp_server/` | 2 | 294 |
- **Discovery is dynamic and Rust has no equivalent**: the ability roster is a side effect of import order via `__subclasses__()`, each ability a process-wide singleton re-instantiated per turn. Rust needs an explicit `const` table, a `linkme`/`inventory` linker section, or a build-script scan. The **three load-time validations** (missing name, duplicate name, discoverable-without-category) plus the alias-collision raise must be re-implemented as a boot assertion or `#[test]` — the compiler will not hand them over. Same for the five capability plugins: `manifest.yaml` stays as the Brain UI credential-form contract, the `entry_class` string indirection dies.
- **"Channel" means two unrelated things in the code being ported**: `configs/channels/` = the LLM prompt/agent channels a turn runs on (one audit counts 13 modules, the other 14 configs — reconcile before writing Rust config sections); `capabilities/` = the message transports. One Rust word must not cover both.
- **Tool DTOs are a separate layer from HTTP DTOs**: 43 `ParamBag`s, a parameter-name registry with key healing, and JSON schema generated at exactly one `@typing.final` site that injects `act_summary` into all 55 tools so no subclass can opt out. Most becomes `serde` + `#[derive(Validate)]`; the single non-overridable schema function stays a deliberate convention — Rust will not enforce it either.
- Skills are already dead: do not port them → memory-search.md §12.6 note (168 files / 5,198 deletions ten hours before the baseline).

## §12.10 Provider layer — 7,472 lines where rule one does not apply
- Laravel for Rust has **no provider abstraction to adopt**; honest fit is "an HTTP client and a config store", everything else is ours.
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
- **11% of the backend**, a **quarter of the "outer edge"**. Six axes vary per vendor and they *are* the porting cost: four auth shapes (key, host+key, keyless-with-`"EMPTY"`-placeholder, and **no credential at all** — Codex CLI shells out to a binary with its own OAuth store and scrubs `OPENAI_API_KEY` from the child env); three tool-calling wire formats plus one platform that **discards tool calls entirely**; a 274-line thinking-level matrix mapping five internal levels onto nine vendor vocabularies, where **five vendors must spell `LOW` out explicitly because they default to the top of their scale — "silence buys the maximum"**; context-window discovery by probe with no model table anywhere, clamped to 200,000 and persisted to a column that then becomes the only window anything is sized against; five vocabularies for cache-hit telemetry; and an error taxonomy whose key function `is_token_limit_message` is a **seven-string prose matcher** with no framework equivalent (Gemini, Codex and every non-OpenAI host have no machine-readable size code).
- **Cancellation is the best native win**: **no streaming anywhere** — every send is one blocking round trip; the UI's typing feel comes from turn-state frames, not tokens. Calls carry `timeout=None` deliberately, so Stop tears the TCP socket down from a watcher thread: `socket_abort.py` (89 lines) keeps a `socket.fromfd()` duplicate across the TLS handshake and calls the *unbound* `socket.shutdown` to dodge a non-thread-safe `SSLSocket.shutdown`. That plus the 16-line poller **disappears** under `reqwest` + `tokio::select!`. Keeping blocking calls with no timeout inherits the whole trick.
- **Streaming is a new feature, not a port**: zero `stream=True`, zero chunk callbacks.
- **Retry is inline, not queued**, so queue backoff is not the substitute: `provider_service.py` — "Retry is NOT this layer's job"; both SDKs built with `max_retries = 0` so nothing re-sends behind Chalie's back. At base the loop was `_send_with_retry` in the MessageProcessor: **3 attempts, no backoff, no jitter, no sleep**, a user-facing toast between attempts, cancel-check each pass; size faults take a separate path (catch `ContextLimit`, compact, re-send, bounded). Current shape changed by drift `2b4d7f27` — see §12.26 below.
- **No tokenizer anywhere, on purpose**: the pre-flight gate is reactive — it reads what the *provider reported* for the previous call on that channel and withholds at ≥90% of the pinned window, then disarms because compaction makes the reading stale. `tiktoken` was removed deliberately and the boot gate exists to stop it coming back. v2 needs `tokenizers` only for the local embedding encoder, not for the spine.
- Two port-forward hazards in the drift window, both to settle before any merge forward: `llm_clients/strata.py` (38 lines) is **new since base and broken** — imported by nothing, absent from `PROVIDER_CLASSES`, imports `STRATA_REASONING_EFFORTS` from `thinking_map.py`, a name that does not exist there, so importing raises `ImportError` → decision 15. And `providers.dimensions` is a **dead column** — written, cached, echoed by the API, read by nothing, because embeddings are hard-wired to the local GTE-ModernBERT encoder: keep it out of the initial migration unless the embedding-provider idea is genuinely returning.
- **Local AI**: of 2,708 lines, roughly **1,100** is model plumbing mapping onto `ort` + `tokenizers`; the other **~1,600** is audio DSP, English text normalisation, chunking policy, failure taxonomies and file bookkeeping — hand-written in any framework. RapidOCR is the hard one: a three-model PP-OCR pipeline (det → cls → rec) whose geometry lives inside the Python library and **has no maintained Rust equivalent** → re-implement pre/post-processing over raw `ort`, or keep a Python sidecar, which is a desktop-packaging decision → decision 14.
- Unnamed client-visible contract: the voice path returns **503 with `Retry-After: 3`** when the model is not loaded.

## §12.16 Turn loop — 11,035 lines, and the honest answer is rewrite
- One subsystem: **55 files, 11,035 lines** — `message_processor.py` plus the 15 services it drives, 28 provider clients, 10 row models, `consumer.py`, the exception types.
- **No framework substitute for any of it.** `#[workflow]` is a deterministic-replay durability model; an act loop is an interactive, live-streaming, user-cancellable computation with a seconds-long latency budget. Pass 7 is a **rewrite in Rust idiom**, the largest single rewrite in the port, and the one place the port is *harder* than the Python it replaces: 1,627 lines of control flow held by nine mutually-back-referencing service objects must be re-shaped before they can be re-written.
- Decide, do not port: **the service mesh** — `__init__` builds nine coordinating services each holding a back-reference to the processor (`_common` rule 3 "each holds this mp"; rule 4 they reach one another only through `self.mp.<service>`); **zero are injectable from outside**; Rust chooses between `Rc<RefCell<…>>` interior wiring and a `TurnContext` struct passed into every service. The docstring says the mesh is *why the file cannot be split further* — that is the seam the Rust design picks and where testability is won or lost.
- **Thread-per-turn → task-per-turn**: `_start()` spawns one OS thread per turn; across the backend **31 `Thread(` sites and 13 `ThreadPoolExecutor` sites**. The recursion in `_step()` (`return self._step()`, line 944) must become a `loop` — there is **no iteration cap and the code says so**, so a deep turn is a Rust stack-overflow risk that does not exist in Python.
- **`_waiters: dict[int, _Waiter]` (line 245) is process-global, in-memory, no DB representation**, shared between `deliver()` and `_drain_lane()`; it is what makes the `wait=True` delegate path work. It is the single point where "move turns onto a queue" and "the caller blocks for the answer" collide — a port that queues turns silently loses every `wait_for` caller. Direct input to decision 8.
- **Post-commit frame deferral has no equivalent**: `_held` is a per-thread `(thread_ident, Vec<emit>)`; `_send()` appends instead of emitting while a transaction is open, `_atomic()` drains it only after commit and drops it on rollback — three sites, all outside tests. Rationale: "a surface told to refetch mid-transaction would read the state from before it." **Most easily-lost correctness property in the subsystem**; needs an owner and an acceptance criterion in pass 7.
- **Cancel is a DB flag, not a signal, and fails open**: `should_stop()` is a single-row PK read of `cancel_requested` polled at **17 sites**; a missing row or read error never stops a turn. The checkpoint in `_send_fitting` *after* the response lands and *before* it is stored is what makes a late-arriving cancel count.
- **`finish()` is a conditional UPDATE, not a save**: `UPDATE turn_executions SET … WHERE id = ? AND ended_at IS NULL`, and `rowcount == 0` means the cancel won and is authoritative. An ORM `save()` would break this.
- **Turn ids are per-channel `MAX(turn_id)+1`**; atomicity is "the single-writer `BEGIN IMMEDIATE` transaction, not a Python lock" — another single-writer-on-one-SQLite-file invariant → decision 8.
- **`turn_executions` is a textbook `#[model]`**: CHECK'd four-state machine (`working`/`completed`/`cancelled`/`crashed`) deliberately **separate** from `cancel_requested` (a cancel after a crash leaves `state='crashed'` with `cancel_requested=1`), plus the partial index `WHERE ended_at IS NULL` serving both the cancel lookup and the boot sweep; `sweep_orphaned()` stamps rows a killed process left open as CRASHED. Port verbatim.
- **Five numeric bounds survive verbatim** — `_MAX_PROVIDER_ATTEMPTS=3`, `_RUNAWAY_TOOL_CALL_LIMIT=5`, `_RUNAWAY_TEXT_LIMIT=3`, `_EMPTY_COMPLETION_STEER_LIMIT=2`, `_CONTEXT_LIMIT_RECOVERY_LIMIT=3`. Tuned against real model failures, not safety margins. The runaway tally keys on canonicalised `(name, params)` — the same key healing the authorisation gate uses, so both guards share one notion of "the same call"; preserve the sharing. (`_MAX_PROVIDER_ATTEMPTS=3` is superseded by drift `2b4d7f27` → corrections.md.)
- **`ContextLimit.recover()` cannot be a `?`-propagated error**: a retry-with-side-effects handler returning control to the loop — write the hand-over, dispatch the compactor, deliberately *do not resend*. Port as a `Result` arm keeping the `suppress_history ⇒ re-raise immediately` short-circuit, or a channel with no history burns three compactions on a byte-identical request.
- **The prompt is append-only and cache-shaped on purpose**: `cache_prefix=True`, one opening user message, then append-only until a compaction rewrites history — re-rendering would make the provider re-read it from scratch at every step. **A cost property, not a style choice**; breaking it silently raises provider spend.
- **Compaction lives in its own table** so a compaction never moves a `turn_id`, and the MAIN watermark is clamped below the in-flight turn's first row so a compaction cannot fold the running turn. Keep the table split; do not fold it into `transcript`.
- **The wire gate is one function**: `broadcast_as()` decides in one place that an internal channel — memory step, compaction, hand-over, gist — never reaches the browser: `message_processor.py:393-413`, plus the narrower seeding silence at `tool_call_service.py:246-270`.
- Fix rather than port: `_delegate.py:197` tells callers a delegate "exhausted its iteration budget". There is no iteration budget.
- Superseded by drift: the hand-over/compaction description above describes code that no longer exists upstream (`28fb4838`, then `54800b0a`) → upstream-drift.md.

## §12.17 Test harness — 42,013 lines to port, and not one machine-enforced gate
- Source: `15-ops-build-crosscutting.md` §4 (that audit died after §4, so this is the plan's record of what landed). Measured at `cf9fa264` via `git archive`, not from the dirty local tree (42 commits older, ~10k more test lines).
- **The assumption the whole ladder rests on is false**: §8's "Done when" column implies something green to be done-when against. There is not.
| | |
|---|---|
| First-party Python (excl. `tests/`) | **545 files / 70,348 LOC** |
| Test files / defs / classes | **211 / 821 / 299** |
| Test LOC | **42,013** in test files, **43,849** for the whole `backend/tests` tree |
| Ratio | tests are **59.7%** of first-party LOC |
| Shared harness | **1,836 LOC** — `conftest.py` 431, `_delegates.py` 542, `_browser_live.py` 424, `helpers.py` 238, `_registry_invariants.py` 114, `_tool_result_harness.py` 66, `restx_test_app.py` 21 |
| Fixtures / mock sites / parametrisations | **119** `@pytest.fixture`, **274** patch+monkeypatch, **69** parametrize, **0** xfail |
- **No CI test gate at all**: four workflow files, 236 lines, identical at base and now — `install-verify.yml` (99, **post-merge push to `main`**, 10-row Linux matrix plus one macOS row), `docker-publish.yml` (39, on tag), `desktop-publish.yml` (64, on release), `codeql.yml` (34, Monday cron). **Zero pytest, mypy, vitest, Playwright or Sonar jobs.** `sonar-project.properties` points at `backend/coverage.xml`, which is never produced and does not exist.
- The unit suite is a prose convention: `docs/CONTRIBUTING.md:48` says `pytest -m unit -q` "must pass before any merge — no exceptions", `:45` promises "three markers, three jobs" — **zero jobs**. `backend/pytest.ini` sets `addopts = -x --strict-markers`, so a bare `pytest` **stops at the first failure**. Tiering is by marker, not directory: 172 of 211 files set `pytestmark` at module level (156 unit, 10 e2e, 6 integration); `tests/unit/` and `tests/integration/` each contain exactly one file. Net **≈808 unit / 36 e2e / 6 integration**. `CLAUDE.md:7` records the real three tiers — unit here, nightly scenarios in a separate `chalie-nightly-test` repo, benchmarks there too; neither exists in this tree nor runs in CI.
- **The one enforced gate is the one Rust deletes**: the type check runs *as a test* — `tests/test_static_typing_gate.py` (4 functions) shells `mypy` over a hand-maintained `_PACKAGES` roster, the fourth reddening the suite if a package exists on disk but is missing from the roster. That coverage-completeness check **needs no Rust analogue** — a cargo workspace cannot forget a package. "We drop mypy" must not be read as "we drop the gate".
- Ports cleanly: `conftest.py`'s strategy is already Laravel's — build a golden template DB, copy it per test, exactly the framework's numbered per-test database copies. Keep verbatim: the **random-DEK autouse fixture** (600,000 PBKDF2 iterations × 821 tests is minutes of pure wait) and the `_quiesce_*` fixtures → "do not register `#[schedule::tasks]` in the test profile". `@pytest.mark.parametrize` → `rstest`/`test_case`. Frontend tests (42 vitest specs / 12,630 LOC, 13 Playwright specs that **throw unless `CHALIE_BASE_URL` points at a running instance**, zero tests in `packages/shared`) belong to the Vue workstream → frontend.md.
- Must be authored, not translated: **the Rust gate** (`cargo fmt --check`, `clippy -- -D warnings`, `cargo test`, `cargo llvm-cov`, plus the workflows); **a Rust install-verify matrix** — today's asserts five things against a real install: `/ready` green, the interface served, **Chromium driving a live page**, a **Kokoro → Moonshine voice round trip**, and **Deno executing a script**, depending on 38 Python wheels, three ONNX model sets and a Deno runtime; **tests that do not exist** (no scheduler, watchdog or cognition-job tests to translate — pass 5's "a scheduled prompt fires on time" is a test we invent); **the harness invariants themselves** — `tests/_registry_invariants.py` and `tests/_tool_result_harness.py` encode ability-roster validity and the tool-result shape across all 55 tools, and must land as Rust boot assertions or `#[test]`s.
- **119 of the 274 mock sites patch module-level mutable state** — `_vault_state`, `TelemetryService._cache`, `McpClientService._connected`, `FileMapperService._SECURE_DIR`. **119 is the testability debt of the port**, lining up exactly with the 13 process-global rows in desktop.md and the `_waiters` finding above: fix the globals once and 119 tests port as a side effect; ignore them and the suite is rewritten from scratch.
- **SQLite cost of decision 1, with a number**: parallel per-test numbered databases are PostgreSQL/MySQL only; on SQLite every test shares one never-committed transaction, so the suite runs **serially**. 821 tests against 42,013 lines of assertions, single-threaded, a real SQLite file per test — measure it in pass 2, do not guess.
- Ownership: unowned today. Minimum gate (`fmt`, `clippy -D warnings`, `cargo test`) ships **with the first commit under `rust/`**; the install-verify matrix ships with pass 10; treat the 119-globals list as a work item feeding every pass.

## §12.26 Second backend drift — the provider retry policy, invalidating §12.10's failure model
- `2b4d7f27`, Dylan, 19:02 CET on 3 Dec. Two files: `backend/controllers/message_processor.py` (+78), `backend/tests/conftest.py` (+14).
- A failed provider send is now retried **10 times** with exponential backoff — 1 s, then doubling, capped at **512 s**, "about 17 minutes in all". Before: **3 back-to-back attempts**, no wait, which "all failed within a fraction of a second whenever the model server was restarting or briefly down, and turns, subagents above all, crashed". A Stop or cancel during a wait ends the turn **within a second**.
- The Rust `ProviderClient` trait (decision 16) must carry the 10-attempt, 1 s → 512 s schedule as *behaviour in the boundary*, not caller-side boilerplate, or the port regresses a reliability fix that exists because the model server restarts.
- **The ~17-minute figure is a process-model input**: a turn legitimately parked in backoff changes what "alive" means in the desktop/health contract and interacts with sidecar health/ready polling — a worker in provider backoff is not dead, and a supervisor that treats it as such kills a turn about to recover → decisions 8 and 7.
- **Cancellation must be honoured inside the wait**: "Stop ends the turn within a second" is a deliberate behaviour with a test behind it; in Rust that is a `select!`/`tokio::time::sleep` race against a cancel token, not a sleep loop. Port the property, write the test.
- `conftest.py` (+14) means the harness gained fixtures — §12.17's counts move again; re-measure at rebase. Pass 1A/1B still unaffected: no schema, no migration, no HTTP route.
