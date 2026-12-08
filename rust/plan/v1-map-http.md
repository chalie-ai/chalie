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

