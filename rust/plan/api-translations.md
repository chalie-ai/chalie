SOURCE: api.md §7.2 (direct translations) and §7.3 (auth translation), monolith PORTING_PLAN.md §7 395-464 — moved verbatim out of api.md on 6 Dec so each chunk loads under 8 KB; api.md now carries a pointer here. Nothing re-measured, no claim rewritten, every `path:line`, API name and quoted string byte-for-byte.
LOAD-WITH: api.md (surface today, the LOCKED wire contract, response envelope, pass 1B acceptance), identity.md (auth today), config-identity.md, desktop-realtime.md, corrections-reversed.md (the SSE and upgrade rows), decisions.md #2 #3 #4 #17, framework-fit.md (§3 substitution map)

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
