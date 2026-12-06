SOURCE: monolith §12.10 756-784 (provider wire/retry/vault part) + §12.26 1198-1214. §12.10 and §12.26 now live HERE ONLY — python-surface.md carries a one-line pointer to this file. The two bullets the compression had dropped (the local-AI model stack with RapidOCR, and the voice path's not-loaded contract) were moved verbatim to channels-media.md; 75 + 28 value tokens from python-surface.md's copies were re-grepped against this file to prove nothing else was lost. EDITED: prose→bullets, nothing re-measured
LOAD-WITH: runtime.md, decisions.md (#15, #16), upstream-drift.md, channels-media.md (local AI, OCR, transports), test-harness.md (§12.17 counts)

# PROVIDERS — 7,472 lines where rule one does not apply (§12.10, §12.26)

- Laravel for Rust has **no provider abstraction to adopt**; honest fit = "an HTTP client and a config store", everything else is ours.

| group | files | LOC |
|---|---|---|
| `services/llm_clients/` — 21 platforms + shared base | 28 | **3,519** |
| Contract + DTO (`provider_client` / `provider_api` / `llm_service`) | 3 | 327 |
| Orchestration + telemetry | 6 | 735 |
| Config / admin / probing | 5 | 1,375 |
| HTTP edge (wizard, roles, model lists, test) | 17 | 806 |
| Thinking levels + vision provider | 9 | 710 |
| Credential vault (`vault_service.py`) | 1 | 545 |
| **Total** | **68** | **7,472** — **8,017** with the vault |

- **11% of the backend**, a **quarter of the "outer edge"**. Six axes vary per vendor; they *are* the porting cost:
  - 4 auth shapes: key; host+key; keyless-with-`"EMPTY"`-placeholder; **no credential at all** — Codex CLI shells out to a binary with its own OAuth store and scrubs `OPENAI_API_KEY` from the child env.
  - 3 tool-calling wire formats + 1 platform that **discards tool calls entirely**.
  - 274-line thinking-level matrix mapping 5 internal levels onto 9 vendor vocabularies; **5 vendors must spell `LOW` out explicitly because they default to the top of their scale — "silence buys the maximum"**.
  - Context-window discovery by probe, no model table anywhere; clamped to 200,000; persisted to a column that then becomes the only window anything is sized against.
  - 5 vocabularies for cache-hit telemetry.
  - Error taxonomy whose key function `is_token_limit_message` is a **7-string prose matcher**, no framework equivalent (Gemini, Codex and every non-OpenAI host have no machine-readable size code).
- Cancellation is the best native win: **no streaming anywhere** — every send is one blocking round trip; the UI's typing feel comes from turn-state frames, not tokens. Calls carry `timeout=None` deliberately, so Stop tears the TCP socket down from a watcher thread: `socket_abort.py` (89 lines) keeps a `socket.fromfd()` duplicate across the TLS handshake and calls the *unbound* `socket.shutdown` to dodge a non-thread-safe `SSLSocket.shutdown`. That + the 16-line poller **disappears** under `reqwest` + `tokio::select!`. Keeping blocking calls with no timeout inherits the whole trick.
- Streaming is a new feature, not a port: zero `stream=True`, zero chunk callbacks.
- Retry is inline, not queued → queue backoff is not the substitute: `provider_service.py` — "Retry is NOT this layer's job"; both SDKs built with `max_retries = 0` so nothing re-sends behind Chalie's back. At base the loop was `_send_with_retry` in the MessageProcessor: **3 attempts, no backoff, no jitter, no sleep**, user-facing toast between attempts, cancel-check each pass; size faults take a separate path (catch `ContextLimit`, compact, re-send, bounded). Current shape changed by drift `2b4d7f27` (below).
- No tokenizer anywhere, on purpose: the pre-flight gate is reactive — reads what the *provider reported* for the previous call on that channel and withholds at ≥90% of the pinned window, then disarms because compaction makes the reading stale. `tiktoken` removed deliberately; the boot gate exists to stop it coming back. v2 needs `tokenizers` only for the local embedding encoder, not for the spine.
- 2 port-forward hazards in the drift window — settle before any merge forward:
  - `llm_clients/strata.py` (38 lines) **new since base and broken**: imported by nothing, absent from `PROVIDER_CLASSES`, imports `STRATA_REASONING_EFFORTS` from `thinking_map.py`, a name that does not exist there → importing raises `ImportError` → decision 15.
  - `providers.dimensions` is a **dead column** — written, cached, echoed by the API, read by nothing; embeddings are hard-wired to the local GTE-ModernBERT encoder. Keep it out of the initial migration unless the embedding-provider idea is genuinely returning.
- **Local AI** — the local model stack, its porting split, RapidOCR's three-model pipeline and decision 14 — and the voice path's "model not loaded" HTTP contract: both moved **verbatim to channels-media.md**, because they are media and on-device inference, not the provider wire. Nothing else in §12.10 changed.

## §12.26 second backend drift — retry policy, invalidating §12.10's failure model
- `2b4d7f27`, Dylan, 19:02 CET on 3 Dec. 2 files: `backend/controllers/message_processor.py` (+78), `backend/tests/conftest.py` (+14).
- A failed provider send is now retried **10 times** with exponential backoff — 1 s, then doubling, capped at **512 s**, "about 17 minutes in all". Before: **3 back-to-back attempts**, no wait, which "all failed within a fraction of a second whenever the model server was restarting or briefly down, and turns, subagents above all, crashed". A Stop or cancel during a wait ends the turn **within a second**.
- The Rust `ProviderClient` trait (decision 16) must carry the 10-attempt, 1 s → 512 s schedule as *behaviour in the boundary*, not caller-side boilerplate, or the port regresses a reliability fix that exists because the model server restarts.
- **The ~17-minute figure is a process-model input**: a turn parked in backoff changes what "alive" means in the desktop/health contract and interacts with sidecar health/ready polling — a worker in provider backoff is not dead; a supervisor treating it as such kills a turn about to recover → decisions 8 and 7.
- **Cancellation must be honoured inside the wait**: "Stop ends the turn within a second" is deliberate behaviour with a test behind it; in Rust a `select!`/`tokio::time::sleep` race against a cancel token, not a sleep loop. Port the property, write the test.
- `conftest.py` (+14) = harness gained fixtures → §12.17's counts move again (that section now lives in test-harness.md); re-measure at rebase. Pass 1A/1B unaffected: no schema, no migration, no HTTP route.
