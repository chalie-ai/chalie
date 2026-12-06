# HTTP API — surface today and Pass 1B translation
LOAD-WHEN: writing or reviewing anything under `rust/src/routes/`, a handler, DTO, middleware, or pass 1B acceptance
RELATED: decisions.md #3 #4, frontend.md, desktop.md, python-surface.md, state.md, api-translations.md, identity.md
SOURCE: §2.2 (120-137), §7 (395-464). §7.2 and §7.3 moved to api-translations.md on 6 Dec; §7.6 realtime lives in desktop.md and desktop-realtime.md

## Surface today — Flask + Flask-RESTX, hand-rolled contract
- Maps onto Laravel routing cleanly: the part that ports without a rewrite.
- `api/endpoint.py` — `Endpoint` base owns **all** route generation, auth and error envelopes. Per mounted group:
  - `GET /api/{slug}/all` → `get_all(page, limit)` · `GET /api/{slug}/<id>` → `get(id)` · `POST /api/{slug}/<id>` → `post(id, data)`, id `-1` = *create* · `DELETE /api/{slug}/<id>` → `delete(id)`
- `api/action.py` — `Action(slug, verb)` → `/api/{slug}/{verb}` and `/api/{slug}/{verb}/<id>`; kebab-case verbs only; nested resources are actions (`GET /api/lists/items/<list_id>`)
- `api/routes.py` — single mount table, plus an import-time check that refuses to boot if a declared controller is missing from it
- **12 `Endpoint` classes + 39 `Action` classes = 51 entries in the `ROUTES` table, across 19 slugs.** Re-measured 6 Dec by parsing the table itself: 51 entries, 12 endpoint-style, 39 action-style, 12 classes in `api/endpoints/`, 39 mounted classes in `api/actions/*`. **The "55" that ran through this plan (§2.2, §7.7, `ladder.md`, `database.md`) was wrong** — the 43 action figure over-counted by 4 → corrections.md. The 82 CRUD-named methods re-verified identical; `api/actions` holds 60 `def`s in total.
- Slugs: `agents`, `asks`, `browser`, `capabilities`, `files`, `lists`, `mcp-clients`, `mcp-server`, `memory`, `policies`, `projects`, `providers`, `scheduler`, `settings`, `snapshot`, `threads`, `tool-calls`, `voice`, `wrappers`
- Outside the ROUTES table: `api/user_auth.py` (`/api/auth/status|register|login|logout`); `api/system.py` 9 routes (`/api/system/status`, six `/api/system/observability/*`, `/api/system/settings/<key>`, `/api/system/network`); health namespace (`/health`, `/ready`, `/metrics`); static/SPA for `/`, `/login`, `/on-boarding`, `/brain`
- Auth: `api/auth.py::require_auth` — signed `chalie_session` cookie first, `Bearer <token>` via `wrapper_tokens` second; **both refuse while the vault is sealed**; `cookie_only_methods` marks handlers a bearer wrapper may never call
- Errors: `EndpointError`/`NotFoundError`/`ForbiddenError` → one uniform JSON error envelope in the base class; handlers never build error bodies
- DTOs: `api/dto/`, `api/request/` (19 modules), `api/response/` (28 modules) — pydantic, one typed contract per direction, plus a swagger bridge
- Realtime: `flask-sock`, two sockets — `/ws` (turn/tool frames, asks, live state) and `/ws/browser/<tab_id>` (browser hand-off: key, mouse, wheel, size) → desktop.md

## Why this pass is cheap (§7.1)
- Handlers are plain functions, paths declared in exactly one place, request/response contracts typed, errors raised not hand-built, import-time guarantee no declared controller is unmounted — Laravel has all four natively.
- Strengthened by Laravel: routes keyed by **handler function identity** (rename is compiler-propagated); a validated struct **must** declare `anyone` / `authenticated` / `authorize(..)` or it does not compile → authorisation stops being implicit.

## §7.2 Direct translations and §7.3 Auth translation → api-translations.md
- The Chalie-to-Laravel translation table (`resource!`, the death of the `-1` create sentinel, typed path extractors, `Valid<T>`/`Sometimes<T>`, the error enum, the Swagger loss, CORS and the sealed-vault middleware) and the whole auth translation — including its **gap, unverified** row on long-lived bearer tokens — are in api-translations.md. Load it whenever you touch a handler, a route or the auth stack.

## Wire contract — LOCKED, go RESTful now (decision 3, Dylan 2 Dec; chosen over keeping paths verbatim)
- Chalie's URLs are not REST: `GET /api/lists/all`, `POST /api/lists/4` where `-1` means create, `GET /api/lists/items/4`. Replaced by the seven standard verbs **in pass 1**.
1. **No route-for-route diff against Python.** §2.2 above is a mapping table (Python path → Rust path → handler), not a mirror. Pass-1 comparison test is behavioural: same request shape in, same envelope out.
2. **Three clients change in the same pass** — chat bundle, Brain bundle, wrapper/paired-device API. Nothing may assume old paths. The wrapper contract has external consumers → document it explicitly when its routes are written.
3. **`-1` create sentinel deleted, not ported**; likewise verb-overloaded `POST` where the body decides the operation.
4. **Nested resources stay nested**: `/api/lists/items/{id}` → `/api/lists/{list}/items/{id}` or flat `/api/list-items/{id}`; decide per group, `resource!` handles both.
5. **`route:list` is the source of truth** for the new surface — the artifact frontend work is written against → frontend.md.
6. **No compatibility shim planned.** If one is needed for the wrapper API, raise it as a decision before writing it.

## Response envelope (§7.5)
- Today: every success wrapped in `{"result": …}` plus a `pagination` block; every failure in one error envelope. Laravel's paginator serialises to its own shape.
- **Pass 1 keeps reproducing the envelope** — one function, and all error semantics live in it; rewriting it alongside the paths loses the behavioural comparison.
- Flagged, not re-decided: REST paths + a `{"result": …}` body is a half-move — idiomatic URLs, legacy body. Moving to Laravel's paginator/response shapes is a clean **pass-2** task, taken at the same moment the frontend is rewritten against new paths. One change, one client break, not two.

## Realtime (§7.6) → full treatment in desktop.md
- Decision **9 ANSWERED 6 Dec: framework broadcasting, option B** — but functionality first, framework only where it fits. `/ws` fan-out → broadcasting + Echo + Reverb. **Cost, measured from the crate docs:** Reverb is a **separate process** (`reverb:start`, off-by-default `reverb` Cargo feature) and broadcasts travel **through the queue**, so UI fan-out = app + queue worker + Reverb. `/ws/browser/<tab_id>` carries inbound `BrowserKey/Mouse/Wheel/Size/Text` input plus screencast frames (`api/websocket.py:12-22`) — not a channels-and-events shape, so spike 0b now asks "can Reverb carry the viewer path" rather than "may we add a raw route" → decisions.md #9.

## Pass 1B acceptance (§7.7)
1. `src/routes/api.rs` mounts all **51** controller groups (19 slugs); `route:list` matches the §2.2 **mapping** table — new REST paths, not today's literals.
2. Every handler request type is a `Valid<T>` with an explicit authorisation declaration.
3. Typed error enum reproduces the current envelope for 400/403/404/405/422.
4. `#[laravel::test]` coverage per group — at minimum the same happy path each Python REST test covers.
5. `broadcast::fake()` assertions wherever a turn frame is emitted.
