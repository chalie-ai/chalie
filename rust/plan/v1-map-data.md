# V1 MAP — data layer

Rust file -> v1 sources it mirrors, at base cf9fa264.
Relocated out of code comments 7 Dec (Dylan: "Delete"). Full prior commentary: git show 2b46e6f3:rust/<path>.

Rule (DEV-WORKFLOW): no comments/docstrings in code. Exceptions unused — 0 `Invoked by` lines existed and 0 `#[command]` items, so no docstring here was runtime data. `#[allow(...)]` attributes are directives, kept.
Prefixes stripped: `src/` removed, `database/migrations/2026_12_02_` -> `db/mig/`, `database/seeders/` -> `db/seed`, `.rs` removed.

db/mig/000100_create_identity_tables: api/dto/auth.py:20, services/auth_service.py:53
db/mig/000300_create_conversation_tables: controllers/message_processor.py:820, services/turn_serializer_service.py:106
db/mig/000400_create_memory_tables: backend/services/versioned_database_service.py:193, models/data_graph.py
db/mig/000550_create_auth_sessions_table: backend/services/auth_session_service.py, backend/tests/test_preflight_login.py
db/seed/policy: backend/services/policy_manager.py:203, policy_manager.py:212
models/agents: agent.py:41, backend/models/agent.py
models/auth_sessions: auth_session_service.py, auth_session_service.py:36, backend/services/auth_session_service.py:20, backend/tests/test_preflight_login.py
models/compactions: backend/models/compaction.py, compaction.py:1
models/data_graph_edges: backend/models/data_graph.py
models/emails_sent: backend/models/email_sent.py, email_sent.py:1, email_sent.py:39
models/episodes: backend/models/model.py:57, backend/models/transcript.py:447, episode.py, transcript.py:442
models/list_items: backend/models/list_item.py, list_item.py, list_item.py:41
models/lists: api/endpoints/lists.py:59, backend/models/list.py, list.py:120, list.py:47
models/llm_call_log: backend/models/llm_call_log.py, services/llm_log_service.py
models/mcp_client_servers: backend/models/mcp_client_server.py, backend/services/mcp_client_service.py:198
models/memory_map: abilities/save_map.py:83, backend/models/memory_map.py, memory_map.py:60, memory_map.py:80, save_map.py:83
models/message_queue: backend/models/message_queue.py, message_queue.py:12, services/message_queue_service.py:73
models/plan_tasks: backend/models/plan_task.py, plan_task.py:24
models/policy_blocked_log: abilities/_read_guard.py:146, backend/models/policy_blocked_log.py, policy_blocked_log.py:47, policy_blocked_log.py:48, policy_blocked_log.py:66
models/projects: backend/models/project.py
models/providers: backend/models/provider.py:53, backend/services/provider_db_service.py:51
models/scheduled_items: backend/models/scheduled_item.py, scheduled_item.py:57, services/cron_schedule.py
models/settings: backend/models/setting.py, backend/models/setting.py:98
models/tool_calls: abilities/_read_guard.py:146, backend/models/tool_call.py, services/tool_call_service.py:77, tool_call.py:100, tool_call.py:47, tool_call.py:90
models/tool_configs: backend/models/tool_config.py, tool_config.py, tool_config.py:78
models/transcript_file: backend/api/actions/files/preview.py:7, backend/api/endpoints/threads.py:283, backend/controllers/message_processor.py:820, backend/services/turn_serializer_service.py:106
models/transcript_thinking: backend/models/transcript_thinking.py, transcript_thinking.py:60
models/turn_executions: backend/models/turn_execution.py, turn_execution.py:28, turn_execution.py:40, turn_execution.py:62
models/user_synthesis: backend/models/user_synthesis.py, user_synthesis.py:31, user_synthesis.py:47
models/vault_config: backend/services/vault_service.py:413, vault_service.py:413
models/vault_secrets: services/vault_service.py
models/wrapper_tokens: backend/services/wrapper_auth_service.py:46, wrapper_auth_service.py:178, wrapper_auth_service.py:61
