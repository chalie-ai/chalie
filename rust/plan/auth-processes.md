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

**Still Chalie code — measured, three items, not "all the crap":**
1. **The vault predicate.** `Authenticate` knows about sessions, not about a sealed vault. v1's coupling is one line — `services/auth_session_service.py:124`: `if not get_vault_service().is_unlocked(): return False`, docstring *"a sealed vault fails the check even for a live token"*. It must sit in the v2 guard path, otherwise a restart comes up sealed while the session cookie survives in SQLite and every route answers with a vault that cannot decrypt anything. Already an invariant with its own v1 test: `backend/tests/test_logged_in_means_vault_unlocked.py`. **Cheap form in Rust: store a boot epoch in the session at login, compare it to the process's live epoch in the guard** — sealed ⇒ not authenticated. Keep it in one middleware so the rule has one home.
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

**Three caveats that change v1 behaviour — all measured in 0.2.0 docs:**
1. **`schedule:run` does not backfill missed minutes after downtime.** v1's dispatcher reads `scheduled_items` from the DB, so keep that design: the framework scheduler only needs *one* per-minute task ("dispatch due `scheduled_items`"), and **our dispatcher owns overdue logic**. That preserves v1 behaviour while still absorbing the crontab. Do not move each `scheduled_items` row into the Rust schedule definition — it would lose the user-editable, backfill-tolerant semantics and re-invent the tool surface.
2. **`without_overlapping` needs a shared cache store** — the default `memory` store "is local to a single process and cannot coordinate across invocations", and each `schedule:run` is its own process. So a `cache` table migration is a **prerequisite**, not optional.
3. **Due tasks run concurrently and `schedule:run` waits for all of them** before exiting; a crash interrupts in-process callbacks, so anything over a few seconds must be a **queued job**, not a callback.

**Tool surface unchanged**, per the ruling: the `schedule` tool (create / update / cancel / list) keeps its interface; its writes become rows the dispatcher job reads.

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

Also missing entirely: **no `jobs`, `failed_jobs` or `cache` table** exists among the 34 migrated tables. Pass 5 cannot run without them — `queue:work` needs the job table and `without_overlapping` needs the cache store (§2 caveat 2). Forward migrations, not edits to `000100`.

## §5 Pass 3 / 5 / 6 acceptance, rewritten to the rulings
- **Pass 3:** one guard on every HTTP route group; MCP untouched; a marked login route; **a test that a sealed vault rejects a live cookie** (port v1's `test_logged_in_means_vault_unlocked.py` — exactly the bug-class the framework cannot cover); wrapper bearer + cookie-only rule preserved.
- **Pass 5:** 4 cron jobs as scheduled tasks + one `scheduled_items` dispatcher; `queue:work`; no v1 `runner.py` / `base.py` port.
- **Pass 6:** `#[event(broadcast(..))]` + private channels + `@laravel/echo-vue` (2.6.3 on npm — the Vue path exists, it was a docs gap not a platform gap) + `reverb:start`; **`/ws/browser/&lt;tab_id&gt;` stays a raw socket route** — it carries inbound `BrowserKey/Mouse/Wheel/Size/Text` and screencast frames (`api/websocket.py:12-22`, `:106-120`), which is not a channels-and-events shape. Spike 0b is now scoped to exactly that one route.

## Pointers — what this chunk does not hold
- Ledger rows: 8 → `decisions.md`; 9, 10, 35 → `decisions-15-28.md` / `frontend.md`; 21 (MCP ingress) → `security-mcp.md`.
- Route table + DTO state → `api.md`, `types-consequences.md`.
- Upstream drift that may rewrite this section → `upstream-drift.md`.
