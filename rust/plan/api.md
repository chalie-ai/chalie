# HTTP API — surface today and Pass 1B translation
LOAD-WHEN: writing or reviewing anything under `rust/src/routes/`, a handler, DTO, middleware, or pass 1B acceptance
RELATED: decisions.md #3 #4, frontend.md, desktop.md, python-surface.md, state.md
SOURCE: §2.2 (120-137), §7 (395-464)

## Surface today — Flask + Flask-RESTX, hand-rolled contract
- Maps onto Laravel routing cleanly: the part that ports without a rewrite.
- `api/endpoint.py` — `Endpoint` base owns **all** route generation, auth and error envelopes. Per mounted group:
  - `GET /api/{slug}/all` → `get_all(page, limit)` · `GET /api/{slug}/<id>` → `get(id)` · `POST /api/{slug}/<id>` → `post(id, data)`, id `-1` = *create* · `DELETE /api/{slug}/<id>` → `delete(id)`
- `api/action.py` — `Action(slug, verb)` → `/api/{slug}/{verb}` and `/api/{slug}/{verb}/<id>`; kebab-case verbs only; nested resources are actions (`GET /api/lists/items/<list_id>`)
- `api/routes.py` — single mount table, plus an import-time check that refuses to boot if a declared controller is missing from it
- **12 `Endpoint` groups + 43 `Action` groups = 55 mounted controllers.** 82 methods named `get_all`/`get`/`post`/`delete`; 49 further verb methods under `api/actions`
- Slugs: `agents`, `asks`, `browser`, `capabilities`, `files`, `lists`, `mcp-clients`, `mcp-server`, `memory`, `policies`, `projects`, `providers`, `scheduler`, `settings`, `snapshot`, `threads`, `tool-calls`, `voice`, `wrappers`
- Outside the ROUTES table: `api/user_auth.py` (`/api/auth/status|register|login|logout`); `api/system.py` 9 routes (`/api/system/status`, six `/api/system/observability/*`, `/api/system/settings/<key>`, `/api/system/network`); health namespace (`/health`, `/ready`, `/metrics`); static/SPA for `/`, `/login`, `/on-boarding`, `/brain`
- Auth: `api/auth.py::require_auth` — signed `chalie_session` cookie first, `Bearer <token>` via `wrapper_tokens` second; **both refuse while the vault is sealed**; `cookie_only_methods` marks handlers a bearer wrapper may never call
- Errors: `EndpointError`/`NotFoundError`/`ForbiddenError` → one uniform JSON error envelope in the base class; handlers never build error bodies
- DTOs: `api/dto/`, `api/request/` (19 modules), `api/response/` (28 modules) — pydantic, one typed contract per direction, plus a swagger bridge
- Realtime: `flask-sock`, two sockets — `/ws` (turn/tool frames, asks, live state) and `/ws/browser/<tab_id>` (browser hand-off: key, mouse, wheel, size) → desktop.md

## Why this pass is cheap (§7.1)
- Handlers are plain functions, paths declared in exactly one place, request/response contracts typed, errors raised not hand-built, import-time guarantee no declared controller is unmounted — Laravel has all four natively.
- Strengthened by Laravel: routes keyed by **handler function identity** (rename is compiler-propagated); a validated struct **must** declare `anyone` / `authenticated` / `authorize(..)` or it does not compile → authorisation stops being implicit.

## Direct translations (§7.2)
| Chalie | Laravel for Rust |
|---|---|
| `Endpoint(slug)` → `/api/{slug}/all`, `/api/{slug}/<id>` | `resource!(handlers::x)` per the RESTful lock → §7.4. `GET /api/{slug}` replaces `/all`; `GET`/`POST`/`PATCH`/`DELETE /api/{slug}/{id}` replace verb-overloaded paths |
| `Action(slug, verb)` → `/api/{slug}/{verb}`, `/…/<id>` | true actions stay as explicit `route::post("/api/{slug}/{verb}", …)` alongside the resource. The `-1`-means-create **sentinel dies**: creation is a real `POST /api/{slug}`; `POST /api/{slug}/{id}` becomes whatever verb it performs |
| `slug` doubles as the URL | **no longer true** — slug becomes the handler module name; rename is compiler-propagated, not a string edit |
| `id_type` coercion, `id_converter = "path"` | typed path extractors; `{path:.*}` for slash-bearing ids (a file path) |
| pydantic request DTOs | `Valid<T>` as the **last** handler argument; `Sometimes<T>` for PATCH partials; `#[transform(lowercase)]` before `unique` rules |
| `max_limit = 100` | validated `limit` with a max rule, then `paginate(limit)` |
| `EndpointError` family + envelope | one `#[derive(Status)]` error enum, per-variant codes, `errors.status::<T>(code)`, one `.render(..)` emitting Chalie's existing envelope shape |
| `@responds(Dto)` swagger bridge | no equivalent in v0.1 docs; OpenAPI generation is not a Laravel-for-Rust feature seen. Swagger loss accepted → decisions.md #4 (CLOSED 5 Dec, "Lose Swagger"); otherwise generate out-of-band from DTO structs |
| `flask_cors` + `deployment_domain` | `src/config/cors.rs` — but `deployment_domain` becomes config, not a live DB read → decisions.md #17 |
| `after_request` headers | `SecurityHeaders` global middleware, already in the default stack |
| preflight-login `before_request` | a `VaultSealed` middleware; global middleware runs **before routing** so it cannot be excluded per-route — put it on the `api`/`web` groups |

## Auth translation (§7.3)
- `users` is a real Laravel model (→ decisions.md #2): `Authenticated<User>`, `Auth<User>`, policies, password reset, `remember_token` apply directly. Only **wrapper tokens** stay a custom guard over `wrapper_tokens`.
- `require_auth` → `api` middleware group; cookie session becomes Laravel session + `Auth<User>`; `g.wrapper_id` becomes a request extension set by a `BearerWrapper` middleware reading `wrapper_tokens.token_hash`.
- `cookie_only_methods` → wrapper-rejecting middleware on those specific routes, so a bearer token gets the same enveloped 403 as today.
- Sealed-vault gate → middleware that 401s until sign-in, with `/health`, `/ready` and `/api/auth/*` outside the group.
- **Gap, unverified:** v0.1 docs cover session auth, guards, policies, social login, password reset, email verification — **no Sanctum-equivalent for long-lived API bearer tokens seen.** Wrapper tokens likely stay a custom guard; confirm before writing it.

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
- `/ws` fan-out → broadcasting + Reverb; `/ws/browser/<tab_id>` is pub-sub-unfit and must stay a raw Axum WebSocket upgrade (spike 0b, → decisions.md #9).

## Pass 1B acceptance (§7.7)
1. `src/routes/api.rs` mounts all **55** controller groups; `route:list` matches the §2.2 **mapping** table — new REST paths, not today's literals.
2. Every handler request type is a `Valid<T>` with an explicit authorisation declaration.
3. Typed error enum reproduces the current envelope for 400/403/404/405/422.
4. `#[laravel::test]` coverage per group — at minimum the same happy path each Python REST test covers.
5. `broadcast::fake()` assertions wherever a turn frame is emitted.
