# Pass 1B — route spine, envelope conversion, pagination parity
LOAD-WHEN: reviewing rust/src/routes.rs, src/http/, src/dto/, or anything decision 35 touches
RELATED: api.md, decisions-15-28.md #35 #42, frontend-pass-1b.md, auth-processes.md, state.md, api-translations.md
SOURCE: split out of api.md 7 Dec 05:00 (decision-35 application + measured runtime proof)

## LANDED 6 Dec 23:30 — `890e828c`, 103 files, the skeleton
Measured by hand off the commit, not from an agent report. `#235` died at ~23:14 (crash notice 23:25, the sixth) after writing and formatting everything below.
- `src/routes.rs` — 299 lines, **108 routes**: 59 GET, 38 POST, 9 DELETE, 2 PUT. 22 `/api/*` prefixes (`agents, asks, browser, capabilities, files, lists, mcp-clients, mcp-server, memory, policies, projects, providers, scheduler, settings, snapshot, threads, tool-calls, voice, wrappers, auth, system`) + 2 non-API groups.
- **Gating is one group attribute**: `gate::gated()` on every group; exactly three routes carry `without_middleware::<Authenticate>()` — `/auth/status`, `/auth/register`, `/auth/login`. That is the whole of decision 37 in code.
- **107 `NotBuilt<T>` stubs** at landing — superseded 7 Dec by the decision-35 conversion below: plain success DTOs as the return type, `laravel::abort!(501, …)` in the body. Same property, no bespoke type.
- `src/dto/` 58 files / 1,401 lines; `src/http/` 1,390 lines; `app.rs` mounts via `.with_routing()`; `lib.rs` declares `dto` / `http` / `routes`.
- Gate: `cargo fmt --all -- --check` clean, `cargo clippy --all-targets -- -D warnings` clean, `cargo check --all-targets` clean, `cargo test` **0 tests** (decision 34).
- **Route-count arithmetic, so nobody re-opens it:** the header of `routes.rs` reconciles 51 controller entries → 108 routes. `Endpoint(slug)` generates `/all` + `/<id>`; `Action(slug, verb)` generates `/{verb}` + `/{verb}/<id>`, and each pair collapses to ONE Rust route `/{verb}/{id?}` where `Params(None)` is v1's create sentinel `-1` (`laravel-rust-http-0.2.0/src/routing/router.rs:56-58`). v1's **326 unimplemented** method registrations exist only to answer an enveloped 405 and are deliberately not mounted — the router 405s a known URI/unknown method on its own.
- **DECISION 35 APPLIED 7 Dec ~05:00** — `src/http/envelope.rs` **deleted**, not kept as the error shape; `src/dto/contract/error.rs` deleted with it; 31 referencing files rewritten. Handler bodies now return plain DTOs (`Json<T>`, `Json<Vec<T>>`) or `NoContent`. Measured: 109 handlers, 98 answer `abort!(501)`, 27 `NoContent` returns, route table unchanged (108 → 108, `comm` diff of handler registrations empty).
- **Runtime proof, by hand, port 8901, fresh DB** (10 migrations, seeded, `cargo build` then `serve`):
  | probe | result |
  |---|---|
  | `POST /api/auth/register` short password | **422** `{"message":…,"errors":{"password":[…]}}` |
  | `POST /api/auth/register` valid | **201** `{"vault_state":"unlocked"}`, `set-cookie chalie_session` HttpOnly SameSite=Lax Max-Age=2592000 |
  | duplicate register | **409** |
  | `GET /api/lists/all` (cookie) | **501** `{"message":"GET /api/lists/all is not implemented"}` |
  | `DELETE /api/lists/abc` | **501**, plain body |
  | `POST /api/auth/logout` | **204**, 0-byte body, rotated cookie |
  | gated route after logout | **401** `{"message":"Unauthorized"}`; `/api/auth/status` → `has_session:false`, `vault_state:"uninitialized"` |
  | bogus bearer | **401** |
  | unknown URI | **404** `{"message":"Not Found"}` |
- **Error bodies are framework-native and content-negotiated:** `Accept: application/json` → `{"message": …}` (44 B), `Accept: */*` or `text/html` → the framework's 3,995-B debug page. No wrapper in either. Source: `laravel-rust-http-0.2.0/src/http/success.rs` (`Created<T>` = 201+JSON, `NoContent` = 204 empty).
- **Two sub-clauses of 35 still unmet, deliberately.** (a) **No `Location` on 201** — `Created<T>` does not set it; the docs say add it via `IntoResponse::with_header`. Deferred to the first real resource-creating handler, because `POST /api/auth/register` has no addressable `GET /api/users/{id}` route to point at and inventing one would be a fake URI. (b) **"totals move to headers" is reopened as decision 42** — the framework ships a paginator (below) that puts totals in the body, so headers means writing the thing the framework already solved.
- **Pagination parity fixed 7 Dec** — v1's rule is **clamp, never reject** (`endpoint.py:322` `limit = min(max(1, limit), self.max_limit)`, default `max_limit = 100`, one override `endpoints/threads.py:62` = **120**; `actions/policies/blocked.py:41` `max(1, min(limit, 500))`). Rust had **no clamp at all** and `BlockedQuery` carried `#[validate(min_value(1), max_value(500))]` — a 422 where v1 silently clamps. Now `Listing::MAX_LIMIT = 100`, `ThreadListQuery::MAX_LIMIT = 120`, `BlockedQuery::MAX_LIMIT = 500`, each with `per_page()` / `page_num()` / `offset()`; the `#[validate]` is gone. Zero call sites read the raw fields, so blast radius was nil. Framework hook: `paginate(per_page)` reads `?page` off the request itself, so `per_page()` is the only value a handler needs.
- **Known accepted divergence:** v1 answers **400 `Invalid pagination`** for `?page=abc` (`endpoint.py:319-320`); 0.2.0's query deserializer falls back to the field default and the handler runs. Replicating it needs raw-string parsing — same class of edge case Dylan ruled not worth reinventing.
- Not done by `#235`: the two auth registrations. `app.rs` has no `.with_auth`, `users.rs` no `#[derive(Authenticatable)]`. `gate.rs` reports them instead of inventing them — correct call, and it is `#237`'s job → INDEX, auth-processes.md.

