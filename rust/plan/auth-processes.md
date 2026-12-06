# AUTH + PROCESS MODEL — ledger rows 8, 37, 38, 39. Measured 6 Dec 22:25, base `cf9fa264`, framework docs `laravel-rust-0.2.0`.

SOURCE: rulings given 6 Dec 22:23 (verbatim below). Owns what was previously scattered across `state.md`, `api.md`, `desktop.md`, `desktop-realtime.md`, `layers.md`, `framework-fit.md`, `config-identity.md`.

## Rulings, verbatim
- Auth: *"Today in python we have a bunch of checks for vault locking and all the crap... With laravel this becomes a simple middleware. Every endpoint except for external agents MCP (which isn't even a route anyway) gains the same middleware... The middleware simply checks if you're logged in or not. If you are, the vault is unlocked, else it redirects you to the login page. Dead simple."*
- Queues/scheduler: *"laravel replaces all of our crontab and background timers with its built-in jobs and scheduler. The tool interface remains the same for the model but every timed job is just a scheduled job in laravel and every scheduled items (for the scheduler tool) is just another scheduled entry. Laravel drives the scheduler via its own artisan schedule command. We just need something like supervisor to ensure the scheduler keeps running."*
- Sockets: *"Laravel gives us reverb (or whatever ships with the rust variant). We use the built-in system and the FE just consumes it the same way it does today. We might need to change the handshake and connection script in the FE slightly but essentially everything remains the same."*

## §1 Decision 37 — auth: what the framework gives, and the three things it does not

**Free from `laravel-rust` 0.2.0** (`docs/authentication.md`, `middleware.md`, `session.md`):
| Need | Native mechanism |
|---|---|
| The guard itself | built-in `Authenticate` middleware; no `#[middleware]` needed for the session half |
| Marking the login route | `#[laravel::auth::page(login)]` on the handler, so the guard knows where to send guests |
| Guest handling | page requests **redirect to login**; a JSON-expecting client or an app with no login page gets **401** |
| Return-after-login | `Redirect::intended` — the guard stores the original `GET` URL in the session |
| Sign-in | `attempt()`: regenerates the session id, stores the user, Bcrypt, auto-rehash when `BCRYPT_ROUNDS` rises |
| Brute force | rate limiting on the login handler (count only failures, `hit()` on failure) |
| Handler access | extract `Auth&lt;User&gt;` / `Authenticated&lt;User&gt;`; `Option&lt;User&gt;` on shared routes |
| Password column | `#[hash(PasswordHash)]` + `#[serde(skip)]` — compile-time refusal to serialise it (pass 2 uses it) |
| User type wiring | `#[derive(Authenticatable)]`. Defaults to fields literally named `id`/`password`/`remember_token`, but honours role attributes: `laravel-rust-http-macros-0.2.0/src/authenticatable.rs:276-283` accepts `id`, `password`, `remember_token`, `username`, `email`, `email_verified_at`; `:113` falls back to name matching; `:153` sets `const LOGIN_FIELD` from the username field. **So our `username` + `password_hash` columns need no rename** — `#[auth(username)]` + `#[auth(password)]`. |
| Guard registration | `Application::configure().with_auth(|auth, _| auth.session::<model::Users<User>>())` — `laravel-rust-0.2.0/src/foundation/mod.rs:567`, takes `impl FnOnce(&mut AuthConfig, &Config) + 'static`. |
| Guest status code | **source-verified, not just docs**: `laravel-rust-http-0.2.0/src/auth/middleware.rs:29-45` — `Authenticate` returns `Err(unauthenticated())` = `Error::new(401, …)` (`:47-58`), and `redirect_guest` returns `None` when `request.expects_json()` (`:63-70`). JSON clients get 401. |

**Still Chalie code — measured, three items, not "all the crap":**
1. **The vault predicate — has a native home, so ~5 lines and not a middleware.** `Authenticate` knows sessions, not sealed vaults. v1's coupling is one line — `services/auth_session_service.py:124`: `if not get_vault_service().is_unlocked(): return False`, docstring *"a sealed vault fails the check even for a live token"*; already an invariant with its own v1 test `backend/tests/test_logged_in_means_vault_unlocked.py`. Otherwise a restart comes up sealed while the session cookie survives in SQLite and every route answers with a vault that cannot decrypt anything. **`UserProvider::find` is the framework's designated slot for exactly this** — `laravel-rust-http-0.2.0/src/auth/mod.rs`: *"Add the conditions that a logged-in user must keep meeting here, such as an account that isn't suspended. When `find` returns `None`, the guard logs the user out."* So a thin Chalie provider wrapping `model::Users<User>` that returns `Ok(None)` when the vault is sealed makes "logged in but sealed ⇒ 401" framework behaviour, and inherits the session-id + CSRF invalidation `logout` already does. `find_for_login` is the login-only twin and explicitly does *not* log out live sessions, so it is the wrong slot for the vault. **Supersedes what this row said earlier in the evening** (store a boot epoch in the session, compare it in the guard): correct but hand-rolled, where a trait method exists. Unverified fallback: whether `model::Users` is wrappable at all; if its fields are private with no delegation path, the predicate returns to a thin middleware. Probe in pass 3 and report as a framework gap if it fails.
2. **The bearer/wrapper credential.** v1 `api/auth.py:27-60` tries the cookie session, then `Bearer` via `WrapperAuthService.validate_bearer`; 401 when both fail. `wrapper_tokens` is modelled (`src/models/wrapper_tokens.rs`) and `migrations/migration_021_drop_mcp_server_token.py` shows MCP no longer uses one — but HTTP still does. So the guard is **one middleware, two credentials**, not the framework's single session guard.
3. **Cookie-only methods.** `api/endpoint.py:359-360` raises `ForbiddenError("This action requires cookie session auth")` when a wrapper bearer hits a `cookie_only_methods` verb. No framework equivalent; carries over as a small explicit rule.

**Route-layer guard surface being deleted, measured:** `api/auth.py` 67 lines + `api/user_auth.py` 222 + `services/auth_service.py` 144 = **433**; `@require_auth` applied at 8 sites in `endpoint.py` (:161,165,169,173,180,184,188,192) + a documented 401 on every generated verb (:267-278). Vault-lock references: **45 hits across 15 files** — worst `capabilities/base.py` 6, `services/vault_service.py` 5, `models/tool_config.py` 5, `services/provider_cache_service.py` 4, `services/dispatch_service.py` 4. **Only 1 file under `api/` references `VaultLocked`** — so the API-layer cleanup is small; the scattered part is in capabilities/services, which passes 4 and 7 own. `services/vault_service.py` (545 lines, key derivation and wrapping) is **not** absorbed by the framework and stays ours.

**MCP exclusion is automatic, not a rule to write:** the inbound MCP server is not an HTTP route (no `Route` registration), so a route-group middleware never sees it. Its ingress question is deferred — ledger row 21 / `security-mcp.md`. Caveat kept from row 21: the listener is still live on this machine.

**401 vs redirect:** because decision 10 keeps the Vue SPA hitting a JSON API, the framework's redirect-to-login path will not fire for API calls — clients get **401** and the SPA routes to login itself, which is v1's behaviour (`auth.py` returns 401, never redirects). The framework redirect only earns its keep if a login page is served framework-side. Recorded so nobody "fixes" v2 into redirecting API traffic.

## §2 Decision 38 — queues + scheduler replace crontab and timers

**v1 surface being replaced, measured:** `backend/cron/` = **8 files / 591 lines** — `base.py` 170, `runner.py` 83, and 4 jobs (`capability_sync`, `garbage_collection`, `memory_hygiene`, `scheduled_items`). Plus **5 files** in `cron/` + `services/` using `asyncio.create_task` / `threading.Timer` / `while True`. `scheduled_items` holds **3 rows** on the live DB (`chalie-1.4.3.sqlite`).

**Framework shape:**
| Need | Mechanism |
|---|---|
| Cron | schedule defined in source (`laravel::schedule`, `Weekday`, …); **one** entry runs it: `* * * * * cd /path/to/app && ./app schedule:run` |
| Dev / long-running | `laravel schedule:work` — invokes `schedule:run` at the start of every minute until stopped |
| Durability | jobs via `queue:work` (`--queue=high,default`), a continuous process; `task::background` for work that need not survive a restart |
| In-process periodic work | `Application::configure().with_ticks(...)`; `when(&#124;host: &Host&#124; …)` picks which process type runs a tick |
| Overlap | `without_overlapping()` takes a lock in the **cache** store |

**Three caveats — 1 and 2 are now RULED (6 Dec, late evening); 3 stands.**
1. **Downtime gap ACCEPTED, and my rationale for the dispatcher is withdrawn.** He was asked about `schedule:run` not backfilling missed minutes: "You are referring to the time where Chalie is offline? We accept that, we don't want to re-invent the wheel for an edge-case." So **no overdue/backfill logic anywhere in v2**. What *does* still constrain the design is a different thing, found in source after his ruling: the schedule registry is **boot-time only** — `Schedule.tasks: Vec<Task>` is `pub(super)` (`laravel-rust-schedule-0.2.0/src/schedule/mod.rs:62`), the only mutating entry points are the `#[schedule::tasks]` closure and `app.schedule()` inside a provider's `register` (`scheduling.md:475`, receiver `&mut Registrar`), and there is no public add/remove after boot. **But** each `schedule:run` is a separate process (`scheduling.md:269`) and `schedule:work` invokes `schedule:run` at the start of every minute — so a boot-time closure **can** query `scheduled_items` and register a task per live row, which is literally his "every scheduled item is just another scheduled entry". Two shapes, **to be settled by a spike in pass 5, not decided here**: **(a)** per-row registration at boot — most native, rows appear in `schedule:list`, needs a row→frequency translation, and a row created via the tool lands at the next minute-tick rather than instantly; **(b)** one per-minute dispatcher task reading the table — thinnest code, no translation, `schedule:list` shows a single entry. Overdue logic is out of scope in both.
2. **RULED: cache store = `database`.** See ledger row 40. There is **no `file` store** in 0.2.0 — the built-in set is `memory` / `database` / `redis` / `failover` / `discard` (`cache.md` Configuration), and the guide states outright that **"New applications use the `database` store, so every process and server shares cached data"** with `CACHE_STORE=database`. `memory` is disqualified because it "is local to a single process and cannot coordinate across invocations"; `redis` is disqualified by his own rule that nothing may be installed alongside Chalie, since 0.2.0 ships only a Redis **client** (`laravel-rust-redis` is a feature-gated client, not a server). `database` costs **no new dependency** — our `database-sqlite` feature already wires `laravel_cache/database-sqlite`, `laravel_queue/database-sqlite` and `laravel_schedule/database-sqlite` (`laravel-rust-0.2.0/Cargo.toml:98-109`). One store then serves all three cross-process needs: `without_overlapping`, `on_one_runner`, and the graceful-stop signal, which `scheduling.md:368` says "travels through the same cache store as the scheduler's overlap locks".
3. **Due tasks run concurrently and `schedule:run` waits for all of them** before exiting; a crash interrupts in-process callbacks, so anything over a few seconds must be a **queued job**, not a callback.

**Tool surface unchanged**, per the ruling: the `schedule` tool (create / update / cancel / list) keeps its interface; its writes become `scheduled_items` rows, read at boot by shape (a) or by the dispatcher task under shape (b).

**No "supervisor" on macOS.** His wording was "something like supervisor". Native answers, in order of fit for this product: the **desktop app supervises its own children** (decision 7's sidecar already owns spawn + process-group teardown) — the primary path, since v2's main deliverable is a Mac app; **launchd** `LaunchAgent` plists for the headless/server install; `supervisord` only as an explicit opt-in for Linux boxes. A plain 1-minute **crontab entry** needs no supervisor at all and is the cheapest correct answer for headless — worth stating because it removes a dependency.

## §3 Decision 8 — LOCKED as a process set (this is what forced it)

Two rulings together decide the question that was DEFERRED. Minimum live processes for full v1 functionality:
| Process | Command | Needed for |
|---|---|---|
| HTTP app | `laravel serve` / the built binary | the API, the SPA, MCP if it stays in-process |
| Scheduler | `app schedule:work` (or cron `schedule:run`) | 4 cron jobs + the `scheduled_items` dispatcher |
| Queue worker | `app queue:work` | queued jobs, **and broadcasts** |
| WebSocket server | `app reverb:start` (behind the off-by-default `reverb` Cargo feature) | `/ws` UI fan-out |

Hard constraint from `docs/broadcasting.md`: *"Laravel delivers broadcasts through your queue. For events to reach the browser locally, your application, a queue worker, and `laravel reverb:start` all need to be running."* So decision 9 = B **implies** the queue worker; Reverb fan-out without it is not available, unless every broadcast is published immediately (`#delivery-and-transactions`) — the lever that collapses 4 processes to 3.

**Desktop consequence, and it is why decision 7 was stuck:** the sidecar must now spawn and supervise **up to three children**, not one — pidfile / single-instance / health contract and process-group teardown all get harder. `laravel dev` starts app + queue worker + Vite but **not** Reverb, so even the dev loop is multi-process. → `desktop.md`, `desktop-realtime.md`.

**Open collapses, in priority order (each removes a whole process and its supervision):**
1. `task::background` + immediate broadcast publication instead of a queue worker, if durability is unnecessary for Chalie's job mix. **Needs a probe, not a guess.**
2. In-process `with_ticks` for anything v1 did with `asyncio` timers, so the scheduler process carries only the real cron jobs.
3. A single supervisor command inside one binary (spawns the children, one PID to own) — cheap to write, and the desktop story becomes 1 process again.

## §4 Decision 39 — `sessions` vs `auth_sessions`: a live contradiction in committed code

Measured just now, `rc-2.0.0` at `825e2997`:
- `rust/database/migrations/0001_01_01_000000_create_sessions_table.rs:3` — header claims it *"Replaces Chalie 1.x's `auth_sessions` table (`schema.sql:74`)"*, and the body is the framework macro `laravel::session::table!();`.
- `rust/database/migrations/2026_12_02_000550_create_auth_sessions_table.rs` — **still creates `auth_sessions`.**
- `src/models/mod.rs` mounts **`AuthSession`** against that table (pass 2 tranche 2).

So the schema has both, one header says one is dead, and a model keeps it live. Recommendation: **framework `sessions` wins** — delete the `000550` migration and the `AuthSession` model, since the guard, `Redirect::intended` and the session driver all read the framework table and nothing in v2 should read the v1 one. Blocked on his word because it is a table deletion after pass 1A shipped.

**Working default while row 39 stays unanswered (6 Dec 23:05 — mine, not a ruling):** framework `sessions` owns web login state; pass 3 registers the session guard against it. `auth_sessions`, its migration and the `AuthSession` model **stay**, because they still back the wrapper-token/vault bookkeeping v1 depends on. One comment line records that it is no longer the web-session store; anything genuinely dead in it is reported rather than removed. A table deletion is not being inferred from a middleware ruling.

**Framework-migration deviation (measured 6 Dec, not yet fixed):** `migrations-1a.md` §Initial migration set specifies three framework migrations, but pass 1A shipped **only one** — `database/migrations/` holds 7 files and `0001_01_01_000001_create_cache_table.rs` + `0001_01_01_000002_create_jobs_table.rs` were never written. So no `cache`, `cache_locks`, `jobs`, `failed_jobs`, `job_batches` or `job_batch_jobs` table exists among the migrated set. Pass 5 cannot run without them. The fix is **two files of one macro line each**, and the macros are real rather than aspirational docs: `laravel-rust-0.2.0/src/cache/mod.rs:56` re-exports `laravel_rust_database_macros::cache_tables` as `tables` and `src/queue.rs:117` re-exports `queue_tables`, both defined at `laravel-rust-database-macros-0.2.0/src/lib.rs:63` and `:68`, each `#[cfg(feature = "database")]`. Cache rows are pruned automatically "roughly once an hour" (`cache.md`), plus `cache:prune`. Do them as **new forward migrations**, not edits to the shipped set — 0.2.0 has no `down()`.

## §5 Pass 3 / 5 / 6 acceptance, rewritten to the rulings
- **Pass 3:** one guard on every HTTP route group; MCP untouched; **the vault predicate in `UserProvider::find`, not a middleware** (§1 item 1); no login-page redirect (source-verified that JSON clients get 401); **a test that a sealed vault rejects a live cookie** (port v1's `test_logged_in_means_vault_unlocked.py` — exactly the bug-class the framework cannot cover); wrapper bearer + cookie-only rule preserved.
- **Pass 5:** 4 cron jobs as scheduled tasks + one `scheduled_items` dispatcher; `queue:work`; no v1 `runner.py` / `base.py` port.
- **Pass 6:** `#[event(broadcast(..))]` + private channels + `@laravel/echo-vue` (2.6.3 on npm — the Vue path exists, it was a docs gap not a platform gap) + `reverb:start`; **`/ws/browser/&lt;tab_id&gt;` stays a raw socket route** — it carries inbound `BrowserKey/Mouse/Wheel/Size/Text` and screencast frames (`api/websocket.py:12-22`, `:106-120`), which is not a channels-and-events shape. Spike 0b is now scoped to exactly that one route.

## Pointers — what this chunk does not hold
- Ledger rows: 8 → `decisions.md`; 9, 10, 35 → `decisions-15-28.md` / `frontend.md`; 21 (MCP ingress) → `security-mcp.md`.
- Route table + DTO state → `api.md`, `types-consequences.md`.
- Upstream drift that may rewrite this section → `upstream-drift.md`.
