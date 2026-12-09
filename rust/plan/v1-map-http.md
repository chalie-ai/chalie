# V1 MAP — http layer

Rust file -> v1 sources it mirrors, at base cf9fa264.
Relocated out of code comments 7 Dec (Dylan: "Delete"). Full prior commentary: git show 2b46e6f3:rust/<path>.

Rule (DEV-WORKFLOW): no comments/docstrings in code. Exceptions unused — 0 `Invoked by` lines existed and 0 `#[command]` items, so no docstring here was runtime data. `#[allow(...)]` attributes are directives, kept.
Prefixes stripped: `src/` removed, `database/migrations/2026_12_02_` -> `db/mig/`, `database/seeders/` -> `db/seed`, `.rs` removed.

dto/contract/attachment: backend/api/dto/attachment.py
dto/contract/auth: backend/api/dto/auth.py
dto/contract/chip: backend/api/dto/chip.py
dto/contract/error: backend/api/dto/error.py
dto/contract/health: backend/api/dto/health.py
dto/contract/message: backend/api/dto/message.py
dto/contract/network: api/dto/boundary.py, backend/api/dto/network.py
dto/contract/observability_errors: backend/api/dto/observability_errors.py
dto/contract/observability_records: backend/api/dto/observability_records.py
dto/contract/observability_tools: backend/api/dto/observability_tools.py
dto/contract/readiness: backend/api/dto/readiness.py
dto/contract/segment: backend/api/dto/segment.py
dto/contract/setting: backend/api/dto/setting.py
dto/contract/system_status: backend/api/dto/system_status.py
dto/contract/write_queue: backend/api/dto/write_queue.py
dto/query/blocked: backend/api/actions/policies/blocked.py:36
dto/query/listing: backend/api/endpoint.py:317
dto/query/memory: backend/api/actions/memory/search.py:39
dto/query/system: backend/api/system.py, system.py:265, system.py:355
dto/query/threads: actions/threads/batch.py:44, endpoints/threads.py:109
dto/request/asks: backend/api/request/asks.py, backend/api/request/asks.py:17
dto/request/browser: backend/api/request/browser.py
dto/request/capabilities: backend/api/request/capabilities.py
dto/request/lists: backend/api/request/lists.py
dto/request/mcp_server: backend/api/request/mcp_server.py
dto/request/mcp_settings: backend/api/request/mcp_settings.py
dto/request/policies: backend/api/request/policies.py
dto/request/projects: backend/api/request/projects.py
dto/request/provider: backend/api/request/provider.py
dto/request/provider_models: backend/api/request/provider_models.py
dto/request/provider_role: backend/api/request/provider_role.py
dto/request/scheduler_item: backend/api/request/scheduler_item.py
dto/request/settings: backend/api/request/settings.py
dto/request/snapshot: backend/api/request/snapshot.py
dto/request/thread_settings: backend/api/request/thread_settings.py
dto/request/wrapper: backend/api/request/wrapper.py
dto/response/agents: backend/api/response/agents.py
dto/response/asks: backend/api/response/asks.py, backend/api/response/asks.py:52
dto/response/browser: backend/api/response/browser.py
dto/response/capabilities: backend/api/response/capabilities.py
dto/response/lists: backend/api/response/lists.py
dto/response/mcp_server: backend/api/response/mcp_server.py
dto/response/mcp_settings: backend/api/response/mcp_settings.py
dto/response/mcp_tool: backend/api/response/mcp_tool.py
dto/response/memory: backend/api/response/memory.py
dto/response/policies: backend/api/response/policies.py
dto/response/projects: backend/api/response/projects.py
dto/response/provider: backend/api/response/provider.py
dto/response/provider_catalog: backend/api/response/provider_catalog.py
dto/response/provider_credential: backend/api/response/provider_credential.py
dto/response/provider_models: backend/api/response/provider_models.py
dto/response/provider_role: backend/api/response/provider_role.py
dto/response/scheduler_item: backend/api/response/scheduler_item.py
dto/response/scheduler_turn: backend/api/response/scheduler_turn.py
dto/response/settings: backend/api/response/settings.py
dto/response/snapshot: backend/api/response/snapshot.py
dto/response/threads: backend/api/response/threads.py
dto/response/tool_calls: backend/api/response/tool_calls.py
dto/response/voice: backend/api/response/voice.py
dto/response/wrapper: backend/api/response/wrapper.py
http/actions/files: actions/files/preview.py, preview.py:57
http/actions/lists: actions/lists/items.py
http/actions/memory: actions/memory/search.py
http/actions/mod: action.py, backend/api/routes.py
http/actions/scheduler: actions/scheduler/turns.py
http/actions/settings: actions/settings/personality.py
http/actions/threads: api/thread_scope.py
http/actions/voice: transcribe.py:32
http/auth: backend/api/user_auth.py
http/endpoints/agents: endpoints/agents.py
http/endpoints/capabilities: endpoints/capabilities.py
http/endpoints/lists: endpoints/lists.py
http/endpoints/mcp_clients: endpoints/mcp_clients.py
http/endpoints/mcp_settings: endpoints/mcp_settings.py
http/endpoints/mod: backend/api/routes.py
http/endpoints/policies: endpoints/policies.py
http/endpoints/projects: endpoints/projects.py
http/endpoints/providers: endpoints/providers.py
http/endpoints/scheduler: endpoints/scheduler.py
http/endpoints/threads: endpoints/threads.py, endpoints/threads.py:177
http/endpoints/tool_calls: endpoints/tool_calls.py
http/endpoints/wrappers: endpoints/wrappers.py
http/envelope: auth.py:47, backend/api/response/response.py
http/gate: backend/api/auth.py
http/health: system.py:48
http/spa: __init__.py:193, __init__.py:260, backend/api/__init__.py:176
http/system: backend/api/system.py, system.py:575
routes: __init__.py, backend/api/routes.py, system.py, system.py:48, user_auth.py

## Re-baselined 8 Dec 22:05 against `d700ec8c` (61 commits past `cf9fa264`)
Citations above are **at base and stay as written** — they are provenance, not a build list. What changed at the tip:
- **Citations that no longer resolve (5):** `backend/api/actions/memory/search.py`, `backend/api/response/memory.py`, `backend/models/memory_map.py`, `backend/abilities/save_map.py`, `backend/models/episode.py`. Every one is memory-layer, every one was already condemned by decision 20 / Memory v4. Affects rows `dto/query/memory`, `dto/response/memory`, `http/gate` neighbours only.
- **Looked gone, are not:** bare `preview.py` = `backend/api/actions/files/preview.py`, `transcribe.py` = `backend/api/actions/voice/transcribe.py`. Short forms are ambiguous; resolve against the tip tree before deleting a row.
- **Route count at tip: 54 = 14 `Endpoint` + 40 `Action`** (base 51 = 12 + 39). Delta: `−memory/search`, `+settings/auto-archive`, `+threads/edit`, `+artifacts`, `+thinking`.
- Two junk rows pointing at `target/debug/build/…mime_types_generated` were removed — build output, never a port target.

## Forward rows (no Rust file yet — the map the next pass writes into)
TODO(pass 15) http/artifacts: backend/api/endpoints/artifacts.py, api/request/artifacts.py, api/response/artifacts.py, services/artifact_service.py, contracts/params/artifact_params_bag.py, artifact_name_params_bag.py, artifact_modify_params_bag.py
TODO(pass 1B) http/thinking: backend/api/endpoints/thinking.py, api/response/thinking.py, services/turn_serializer_service.py (aa177032 split the trace read out of the thread read — `dto/contract/message.rs` currently carries `thinking` inline, the old shape)
TODO(pass 1B) http/threads: backend/api/thread_page.py (3347927a — a thread read returns the newest 20 exchanges, `limit` + `before` validated as positive ints), backend/services/turn_serializer_service.py
TODO(pass 1B) http/envelope: backend/api/__init__.py (7cbafcd2 — zstd/brotli/gzip on JSON only); http/files: backend/api/actions/files/preview.py (7c91ca48 — `private, max-age=604800, must-revalidate` on images only)


## Pass 15 — artifacts HTTP surface (8 Dec, opened at HEAD `e16e0299`, tree left dirty)

**`TODO(pass 15) http/artifacts` above is HALF closed** — the three routes are live, the tool layer is not. Rows as the map wants them:

```
http/endpoints/artifacts: backend/api/endpoints/artifacts.py, services/artifact_service.py
dto/request/artifacts: backend/api/request/artifacts.py
dto/response/artifacts: backend/api/response/artifacts.py
```

**Storage is the filesystem, not a table — proven, no migration written.**
- `backend/services/artifact_service.py:29` — `"""Filesystem store for artifacts: data/artifacts/<visibility>/<name>.html."""`
- `:98` — `_path` = `FileMapperService.get_artifacts_path(visibility, f"{name}{_SUFFIX}")`; `file_mapper_service.py:204` — `base = cls._DATA_DIR / "artifacts"`, `:20` `_DATA_DIR = _CHALIE_ROOT / "data"`.
- private/public switch = the DIRECTORY: `artifact_service.py:12` `VISIBILITIES = (PRIVATE, PUBLIC)`, `:65-76` `set_visibility` = `os.replace` between the two directories; `modified` is the file's `st_mtime` (`:102`), `list_all` = `glob("*.html")` over both dirs sorted `modified` desc (`:87-94`).
- `backend/schema.sql` at tip: **zero** `artifact` matches. `backend/migrations/`: **zero** matches (`git grep -il artifact origin/rc-1.4.0 -- backend/migrations` → no output). v2 matches it with `laravel::config().app.storage_path("app/artifacts")` → `rust/storage/app/artifacts/<visibility>/<name>.html`, beside the one live DB (`src/config/database.rs:6`). Nothing under `rust/database/` was touched.

**Wire shape, verified live 8 Dec** (throwaway DB in `/tmp`, three fixtures, both dirs, then deleted): `GET /api/artifacts/all` → 200 newest-first, `limit=0`→1, `page=3&limit=1`→200 empty, `limit=abc`→**400 `Invalid pagination`** (v1 `endpoint.py:313-322`). `POST /api/artifacts/{id}` → 200, `.html` suffix accepted and stripped, file really moved `private/`→`public/`; `{"visibility":"bogus"}` and `{}` → **422**; unknown name and a leading-dot name → **404 `Not found`**. `DELETE` → **204**, then **404**. Un-gated → 401. No `Location` header: v1 `_post_may_create = False` (`endpoints/artifacts.py:19`) so POST never 201s. No `rest::NEW` branch — POST here only re-visibilities, never creates. `..%2F` and `a%2Fn` ids 404, no path escape.

**`modified` renders in the process timezone, UTC when `TZ` is unset.** v1 `api/response/artifacts.py:23` is `format_date(…, for_ui=True)`, i.e. the person's **telemetry** timezone (`locale_service.py:159-163`), which v2 still has no primitive for — the same open divergence already recorded at `src/http/turns.rs:190-194`. v1's own fallback when there is no heartbeat is UTC, and that is what v2 answers today.

**NOT ported from the 13 v1 files — deferred to the turn-loop pass (decision 59), not this lane:**
- `backend/abilities/artifact.py` (4151 B), `artifact_modify.py` (3621), `artifact_search.py` (3513), `artifact_share.py` (2992) — TOOL layer.
- `backend/contracts/params/artifact_params_bag.py` (841), `artifact_name_params_bag.py` (678), `artifact_modify_params_bag.py` (1180) — the params bags those tools read.
- `backend/configs/channels/artifact.py` (2769) — the `DELEGATE_ARTIFACT` subagent config; `_artifact_path` reads the spawning tool call, so it is turn-loop state, not HTTP.
- `backend/abilities/assets/artifact_template.html` (963) + `ArtifactService.create_if_missing` (`artifact_service.py:48-62`) — the only creator of an artifact is the `artifact` tool, so v2's HTTP surface has no create path and nothing reads the template.
- v1 `cookie_only_methods = {get_all, post, delete}` (`endpoints/artifacts.py:18`) — v2 has no per-route wrapper refusal yet (`src/http/gate.rs:58-81` resolves `wrapper_id` and nothing consults it). Not artifacts-specific: every cookie-only group in v1 waits for that pass.

**Shape, re-cut to decision 63 on 9 Dec 03:10, after `2587ead6` landed mid-pass.** The store is one type, not eight free functions: `pub struct Artifacts { root }` in `http/endpoints/artifacts.rs` owns every filesystem touch (`listed` / `found` / `relocated` / `erased` / `path`), `Visibility` is a closed two-variant enum (`dir()` = the directory, `named()` = the parse) and the three handlers are 6-11 lines each with the id guard written once, inside `found()`, instead of three times at three call sites. `Artifacts` is `pub` on purpose: pass 16's `artifact` tool composes onto this store rather than re-implementing it.
**No trait, and that is the verdict rather than an oversight** — v1 has exactly one store class for artifacts (`ArtifactService`, no siblings) and no per-kind dispatch in `set_visibility`/`list_all`, so a trait here would be an interface with one implementer; idiom 2 (base struct holding the shared state) is what fits. Nothing in the file branches on a type tag to choose behaviour: `Visibility` selects a path component and both branches run the same code, which is the closed-wire-shape case `code-style.md` allows. Still no `#[model(table = "…")]` and still no migration — the proof above is unchanged. 233 → 258 lines; all three gate commands green again; the whole surface re-run live afterwards (401 unauth → 201 register unlocks the vault → 200 newest-first → `limit=abc` 400 → POST moves the `.html` between dirs and is idempotent on the same visibility → 422 missing/bogus → 404 unknown, `..%2F`, `a%2Fn` → DELETE 204 then 404), fixtures and throwaway DB deleted.
`rust/plan/agent-style-forks.md` does **not** exist and was not created — it is outside this lane's allowed writes. The paragraph above is the record until Dylan opens that file.
