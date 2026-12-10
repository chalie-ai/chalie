# Pass 16 — the agent runtime, waved. Started 8 Dec 23:58 under decision 59.
LOAD-WHEN: any commit under `rust/src/agent/`, `rust/src/abilities/`, `rust/src/capabilities/`, `rust/src/tools/`, or when a turn-loop recommendation is due for Dylan's review.
RELATED: turn-loop.md (the 8 Dec v1 read, unchanged), decisions-15-28.md #59 #62, ladder.md pass 16, upstream-commits-e.md rows 62–63
READ BASE: **`~/dev/chalie-v1tip` @ `3e356f5d`** (detached worktree, created 8 Dec 23:56). Never `chalie-rust/backend/` (base `cf9fa264`), never `~/dev/chalie` (stale local `rc-1.4.0`).

## What the block actually measures, at tip
| v1 dir | files | lines |
|---|---|---|
| `backend/abilities/` | 74 | **13,397** |
| `backend/abilities/_*.py` (the core, inside that count) | 12 | **1,440** |
| `backend/capabilities/` | 24 | **5,419** |
| `backend/tools/` | 16 | **3,165** |
| **turn-loop total** | **114** | **21,981** — **34% of v1's 64,392 lines** |
| v2 today, whole port | 156 | 11,237 |

`backend/services/` at tip is **127 files / 19,683 lines** (an earlier note said 22,975 — that was read from the stale checkout; corrected here).

## Rule for wave 1, from decision 59
Like-for-like. Do not redesign. Where Python's shape has no Rust primitive, take the nearest faithful one and **write the fork down below** rather than deciding it. Recommendations are for Dylan's review later; none of them hold up the code.

## Waves
| wave | scope | v1 files | lines | state |
|---|---|---|---|---|
| **W1** | **the core spine**: `Turn`/`Step`/`Thread` vocabulary (tip `a45b5071`), the ability registry, ability + capability base types, the result/enum contract, path + read-guard helpers | `abilities/_*.py` 12 + `capabilities/base.py` | **1,672** | **DONE 9 Dec 05:05 — 14 files / 2,130 lines / 17 traits in `rust/src/agent/`; gate green (fmt 0, clippy -D warnings 2.72 s, check 0); `cargo run --example agent_smoke` prints real output: registry dispatch, schema injection, clamp, and the review window returning hit / no-results / query-failed / invalid-time with v1's exact strings and ±30-min bounds** |
| **W2** | the step loop itself: `_step()` recursion → `loop`, the `_waiters` table, cancellation, the message processor's coordination mesh | **measured 9 Dec at `3e356f5d`, see "What W2 measures" below** | **3,544 direct / 8,867 with its blast radius** (the row's earlier "~1,627 +" was a guess; the direct set is 2.18× it) | **DELIVERED 9 Dec 07:25 — 9 files / 3,773 lines / 26 traits, all in `rust/src/agent/` (no `src/services/`, `lib.rs` untouched: the loop lives beside the spine it drives). Gate green: fmt exit 0, `clippy --all-targets -- -D warnings` exit 0, `check --all-targets` exit 0. The `_waiters` table, providers, queues, broadcasting, MCP and `DispatchService`'s body are residue — listed under "W2 delivered"** |
| W3 | the 16 `tools/` — browser (cdp/pool/tabs/session/screencast), search (router/fetcher/render/transformers), image_preview, image_search | **measured 9 Dec at `3e356f5d`, table in "What W3 measures" below** | **3,165 confirmed** (`find backend/tools -name '*.py' \| xargs wc -l` = 3,165 over 16 files; the row's number is right) | **DELIVERED 9 Dec 15:15 — 17 files / 4,208 lines / 17 pub traits under `rust/src/tools/**`, plus the one line `pub mod tools;` in `lib.rs`. fmt exit 0; clippy and check fail on ANOTHER lane's in-flight `src/dto` change (6 errors, all in `src/http/**`) — see "W3 delivered". The browser family carries a divergence register (forks 33-34) |
| W4 | the 24 `capabilities/` — base + the six device/mail/home/network capability packages | **measured 9 Dec at `8e038a95` (identical to `3e356f5d` for this dir), table in "What W4 measures" below** | **5,419 confirmed** (`find backend/capabilities -name '*.py' \| xargs wc -l` = 5,419 over 24 files; the row's number is right). **23 files / 5,187 lines are W4's**: `base.py` 232 is already ported — W1 put it in `agent/capability.rs:282-377` as `AbstractCapability` | **IN PROGRESS — pass 16 wave 4 (measured 9 Dec 15:55)** |
| W5 | the 74 `abilities/` user-facing tools, artifact family last (it moves at tip, register E row 66) | 74 | 13,397 | not started |

W3–W5 land only after W2 can drive them; W4 and W5 depend on passes 5–8 (queues, broadcasting, providers, memory) for their effects.

## What W2 measures, at tip `3e356f5d` (measured 9 Dec, `wc -l` on the tip worktree)

The loop file is **not** in `backend/services/` — it is `backend/controllers/message_processor.py`, **1,164 lines**. Every count below is that file plus what it imports.

| set | files | lines | note |
|---|---|---|---|
| `controllers/message_processor.py` | 1 | **1,164** | the loop, the `_waiters` table, cancellation, turn/step accounting |
| the services it imports at module level | **14** | **2,380** | the W2 row said 15; at tip it is 14. Biggest: `prompt_service` 443, `dispatch_service` 374, `turn_execution_service` 249, `provider_cache_service` 182, `tool_call_service` 176, `transcript_service` 158 |
| **W2 direct (loop + its 14 services)** | **15** | **3,544** | |
| services it reaches from inside a function | 9 | 1,694 | `vault_service` 545, `voice_transcript_service` 346, `file_mapper_service` 212, `markup` 167, `file_parser_service` 144, `deliberation_ema_service` 126, `deliberation_score_service` 34, `tmp_storage` 47, `thread_gist_message_processor` 73 |
| the abilities and config it drives | 8 | 2,055 | `_delegate` 267, `plan` 227, `message_parent` 217, `thread_compaction` 185, `turn_compaction` 140, `message_subagent` 114, `configs/channels/__init__` 60, `tools/browser/session` 845 |
| the models it imports | 10 | 1,202 | `transcript` 315, `thread` 190, `agent` 147, `tool_call` 105, `turn_execution` 94, `transcript_thinking` 93, `provider_request` 84, `turn_signal` 66, `message_queue` 59, `plan_task` 49 |
| `services/processor_config.py` + `exceptions/` | 1 + 3 | **62 + 310** | the per-turn config base (62) and the turn's error vocabulary (`__init__` 71 + `chalie_exception` 31 + `exception` 208) |
| **blast radius total** | **46** | **8,867** | W2's loop alone reaches more lines than W1+W3+W4 put together |

Two facts the wave table had wrong, corrected here: the loop file lives in `controllers/`, not `services/`; and it drives 14 module-level services, not 15.

## Lane discipline for this pass
Owns `rust/src/agent/**`, `rust/src/abilities/**`, `rust/src/capabilities/**`, `rust/src/tools/**`, and one line in `rust/src/lib.rs` (`pub mod agent;`). **Not** `rust/src/routes.rs`, `rust/src/http/**`, `rust/src/dto/**`, `rust/src/models/**`, `rust/database/migrations/**` — those belong to the artifacts lane (pass 15) and to me.

## Flagged for Dylan's review — do not block on these
Forks are in `agent-style-forks.md` (rows 1–10 as of 9 Dec 05:05). W1 residue:
- `_delegate.py` (2 abstractmethods, in decision 63's ABC list) **not ported** — carried into W2, where the recursion it serves exists. **DONE in W2 (`agent/delegate.rs`, 229 lines) â and at tip it has ONE abstractmethod (`child_config`, `_delegate.py:54`), not two.**
- `_turn_handover_config.py` has **no Rust counterpart and needs none**: added `cb1bd7bd`, deleted `54800b0a` ("the turn's continuation note is gone"), and `54800b0a` is an ancestor of tip `3e356f5d`. Verified 9 Dec 05:05 that no plan file asks for it — an agent claimed this file listed it; it never did. The only mentions anywhere are `upstream-commits.md` (the delete, correct) and `corrections-reversed.md` (a test-count note).
- Eight **injected seams** stand in for v1 collaborators whose subsystems are later passes: `CapabilitySource` (capabilities table), `ManifestSource`, `CredentialStore` (vault), `LocalTime` (TimeFormatterService), `TurnToolCalls` (tool_call rows), `LateReplies` + `AgentLookup` (agents tables), `McpProxy`. Surrounding logic is real; only the dependency is absent. These get real impls in passes 4–8 and W2, not stubs.

## W2 delivered — 9 Dec 07:25 (the step loop)
Nine files, **3,773 lines**, all in `rust/src/agent/`. **No `rust/src/services/` and `rust/src/lib.rs` was not touched**: the loop lives beside the spine it drives, so the lane's "one line in lib.rs" allowance went unused.

| Rust file | lines | v1 at tip `3e356f5d` |
|---|---|---|
| `agent/turn.rs` | 994 | `controllers/message_processor.py` 112-118 (`_without_echoed_calls`), 167-228 (`__init__` → `TurnState::new`), 230-281 (websocket / `_atomic` / the three view properties), 539-544 (`result`), 545-564 (`_drive`), 565-608 (`_step` → `run` + `step`), 609-633 (`_closes_plan`/`_owes_nudge`/`_blocks_waiting`), 773-797 (`_settle`), 958-968 (`_guard_runaway`), 969-987 (follow-ons), 1002-1035 (`_post_turn`, `_close_browser_tab`, `_report_to_caller`, `_voice_presynthesis`) |
| `agent/context.rs` | 433 | same file 634-927: `_record_context_size`, `_track_growth`, `_recover_context`, `_compact_thread`, `_send_fitting`, `_send_with_retry`, `_hold_resend_pause`, `_build_request`, `_build_messages`, `_append_reply`, `_append` |
| `agent/mesh.rs` | 1,144 | the 14 module-level services as ports (2,380 lines) + `services/turn_execution_service.py` 249 + `models/turn_execution.py` 94 (the lane-busy reads) + `exceptions` re-exports |
| `agent/start.rs` | 183 | 1036-1116 (`_setup` + `_preemptive_compaction`/`_read_thread_settings`/`_run_thinking_gate`/`_seed_turn_zero`), 442-467 (`compact_idle`), 798-809 (`_consume_joined`), 119-161 + 390-441 (lane bookkeeping → `queue_waiting`) |
| `agent/writer.rs` | 188 | `services/transcript_service.py` 158 + `_store` 928, `_capture_thinking_trace` 935, `_format` 952, `_open_input_row` 520, `_link_files` 528 |
| `agent/dispatch.rs` | 245 | `services/tool_call_service.py` 176 (`start` 34, `finish` 61, `record` 97, `_transcript_id` 154) + `_run_follow_ons` 972-987 and `_dispatch_tools` 988-1001 |
| `agent/delegate.rs` | 229 | `abilities/_delegate.py` 267 — decision 63's ABC, deferred out of W1, plus its seven free functions |
| `agent/turn_config.rs` | 216 | `services/processor_config.py` 62 + `configs/enums/channels.py` + `configs/enums/config_type.py` |
| `agent/turn_error.rs` | 141 | `exceptions/` 310 — only the members the loop raises or catches |

**26 traits.** 23 ports in `mesh.rs`, one per v1 service the loop drives: `TurnLedger`←turn_execution_service 249 · `TranscriptLog`←transcript_service 158 · `ToolCallLog`←tool_call_service 176 · `PromptSource`←prompt_service 443 · `ModelRunner`←provider_service 124 + provider_cache_service 182 · `CompactionLedger`←compaction_service 90 + turn_compaction_service 57 · `ThreadRows`←models/thread 190 · `PlanBoard`←abilities/plan 227 (its rows only) · `QueueLane`←message_queue_service 72 · `Broadcaster`←services/websocket 82 · `VaultState`←vault_service 545 · `AgentLane`←agent_service 117 + models/agent 147 · `PermissionGate`←policy_manager 154 · `KeyHealer`←key_healer 146 · `GistIngest`←gist_service 73 · `VoiceSynth`←voice_transcript_service 346 · `BrowserLane`←tools/browser* (W3) · `Attachments`←file_mapper_service 212 + tmp_storage · `ThinkingGate`←deliberation_score_service 34 · `Deliverer`/`BlockingDeliverer`←message_processor 294-441 · `Transactions`/`TransactionGuard`←services/database 183. Three more: `ConfigSource`←the processor-config registry, `TurnDispatch`←dispatch_service 374 (its body is W3's), `DelegateAbility`←abilities/_delegate.py.

**Branch shape (measured, wave-2 files).** plain `if` 91 · `if let` 20 · `else if` **1** · `match` 15 (42 arms). Per file (plain-if / if-let / else-if / match): turn 38/13/1/3, context 24/3/0/6, mesh 3/1/0/2, start 8/3/0/0, writer 6/0/0/0, dispatch 2/0/0/1, delegate 10/0/0/1, turn_config 0/0/0/1, turn_error 0/0/0/1. The 91 `if`s are guard clauses and let-chains, not kind dispatch: **zero** `match` on a kind/channel string, **zero** `kind: String` fields, 59 `Arc<dyn …>` in `mesh.rs`, and **zero** `todo!`, `unimplemented!`, `unwrap()`, `expect()` in the nine files.

**Seams.** W2 does not invent a parallel seam for anything W1 already has one for. It calls W1's registry: `context.rs:142` builds each step's tool list with `Registry::build_tools(&active_tools, mcp)`, which is what `CapabilitySource`/`ManifestSource` feed, and `TurnDispatch::mcp` hands back W1's `McpProxy`. `LateReplies`/`AgentLookup` (W1, `agents.rs`) are consumed by `DelegateAbility::replying_tools` and by the `AgentLane` port. `TurnToolCalls` (W1, `read_guard.rs`) is superseded for the loop by `ToolCallLog`, the same v1 service with its full method set (`start` 34, `finish` 61, `record` 97, `_transcript_id` 154). W2 consumed **neither** `CredentialStore` nor `LocalTime`, and that matches tip: `VaultLockedError` is raised by `capabilities/base.py:119-172` and `services/vault_service.py`, never by the step loop — `TurnFailure::VaultLocked` exists in the loop only because v1's `_drive` bare-except stamps CRASHED for whatever an ability raises. W2's new collaborators are the 23 ports listed above; the four a turn cannot run without are `mesh.rs:837 REQUIRED_PORTS` = `TurnLedger`, `TranscriptLog`, `ToolCallLog`, `ModelRunner` — everything else degrades the way v1 degrades when a service write fails.

**Residue — not ported because the subsystem is not in v2, and not faked.**
- The `_waiters` table itself (`message_processor.py:146-153`, module-global `dict[int, _Waiter]` holding an `asyncio` future) and `drain`/`_drain_lane` (381-441): v2 has no asyncio runtime and no process pool. What is ported is the contract — `Mesh::deliver` → `TurnHandle` → `wait()` → `result()`. The process-per-lane model is passes 4-7.
- `DispatchService`'s body (374 lines: policy gate, MCP, key healing, rich rendering, the read cap) — port only; W3 owns it.
- Providers: `ModelRunner::complete` has no impl. The ladder around it is real — 10 waits to 512 s with a 1 s stop-poll, the context-limit recovery (3 tries), the growth tracking and the empty-completion steer (2 tries).
- Broadcasting (`Broadcaster`), queues (`QueueLane`), vault (`VaultState`), memory pointers (`PromptSource`, memory pass), MCP (`McpProxy`) — ports, no impls.
- `place_uploads` 1117-1157 and `_seed_upload_attachment` (files pass), `_maybe_fire_gist` 1158 (`GistIngest`), `_voice_presynthesis` 1026-1035 (`VoiceSynth`), `_close_browser_tab` 1012-1019 (`BrowserLane`), `_report_to_caller` 1020-1025 (`AgentLane`): the call sites are in `drive()`/`post_turn()` in v1's order; only the collaborators are absent.
- `transactions`: `Transactions`/`TransactionGuard` are ports; v2's db API (lara) is async, so the impl bridges in the db pass.

**Gate, run once at a time 9 Dec 07:22:14-07:22:20 in `rust/` with `~/.cargo/bin/cargo` (rustc 1.99.1):** `cargo fmt --all -- --check` exit 0 (0 s, cached after the last `cargo fmt --all`); `cargo clippy --all-targets -- -D warnings` exit 0 (3.64 s, "Compiling chalie" then "Finished"); `cargo check --all-targets` exit 0 (1.54 s). No test target exists in the crate at all (`grep -rc "#\[cfg(test)\]" src/` = 0 files, no `tests/` dir), so W2 added none — flagging it as a crate-wide decision, not a W2 gap.

**Plan-vs-tip corrections, verified at tip `3e356f5d`.** (1) W1's residue bullet above says `_delegate.py` has "2 abstractmethods": at tip it has **one** (`child_config`, `_delegate.py:54`); `grep -c "@abstractmethod"` = 1. The port keeps it abstract (`DelegateAbility::child_config`) and gives `FOLLOW_UP_TOOLS`, `answer_follow_on` and `started` default bodies, so `follow_up` stays the W1 hook the child appends to (row 5's rename rule applies: the delegate hook is `answer_follow_on`, not `follow_up`). **Resolved by W2: `agent/delegate.rs`.** (2) Forks rows **11-17** added for W2 in `agent-style-forks.md`. (3) Re-measured at tip: the loop drives exactly **14** module-level services totalling **2,380** lines (1,164 + 2,380 = 3,544 direct) — the "15" and the "~1,627" in the W2 row above are both wrong, as recorded there.

## What W3 measures, at tip `3e356f5d` (measured 9 Dec 15:02, `find backend/tools -name '*.py' | xargs wc -l`)

The pinned worktree at `/Users/dylangrech/dev/chalie-v1tip` is checked out at `8e038a95`; the 16 files below are
byte-identical there and at `3e356f5d` (verified with `git show 3e356f5d:<file> | wc -l` for all 11 substantive
files), so the counts are the pinned counts. **3,165 over 16 files — the row's number is right.**

| file | lines | Rust counterpart |
|---|---|---|
| `tools/__init__.py` | 2 | `src/tools/mod.rs` (36) |
| `tools/browser/__init__.py` | 4 | `src/tools/browser/mod.rs` (29) |
| `tools/browser/cdp.py` | **504** | `browser/cdp.rs` (331) |
| `tools/browser/pool.py` | **170** | `browser/pool.rs` (119) |
| `tools/browser/screencast.py` | **170** | `browser/screencast.rs` (197) |
| `tools/browser/session.py` | **845** | `browser/session.rs` (1,098) |
| `tools/browser/tabs.py` | **375** | `browser/tabs.rs` (392) |
| `tools/image_preview/__init__.py` | 7 | `image_preview/mod.rs` (10) |
| `tools/image_preview/sniff.py` | 81 | `image_preview/sniff.rs` (102) |
| `tools/image_search/__init__.py` | 0 | `image_search/mod.rs` (10) |
| `tools/image_search/fetcher.py` | 75 | `image_search/fetcher.rs` (83) |
| `tools/search/__init__.py` | 1 | `search/mod.rs` (26) |
| `tools/search/fetcher.py` | **310** | `search/fetcher.rs` (493) |
| `tools/search/render.py` | 70 | `search/render.rs` (55) |
| `tools/search/router.py` | 93 | `search/router.rs` (157) |
| `tools/search/transformers.py` | **458** | `search/transformers.rs` (840) |
| **total** | **3,165** | **4,208 over 17 files** (no tests, but `base.rs` 227 has no v1 file: v1 has no ABC) |

Package subtotals: `browser/` 2,068 (not the 1,628 an earlier note carried), `search/` 932, `image_preview/` 88,
`image_search/` 75, root 2.

## W3 delivered — map, seams, divergences

**17 pub traits**: `Tool`, `Tools`-registry member (base.rs) · `CdpTransport`, `EventSink`, `BrowserCloser` (cdp.rs)
· `Pool` (pool.rs) · `Tabs` (tabs.rs) · `PageBridge`, `BrowserCore`, `ViewSurface`, `PageSessions` (session.rs) ·
`DdgImages` (image_search/fetcher.rs) · `DdgSearch`, `ProviderHttp` (search/fetcher.rs) · `Embedder`, `RouterStore`
(search/router.rs) · `ResponseFormat`, `XmlReader` (transformers.rs). Registries hold `Arc<dyn …>`; adding a tool is
one type plus one registration line (forks 30).

**Branch shape** (`if`/`match` per file): base 0/0 · browser/mod 0/0 · cdp 12/4 · pool 0/0 · screencast 1/0 ·
session 25/6 · tabs 5/1 · image_preview/mod 0/0 · sniff 4/0 · image_search/mod 0/0 · image_search/fetcher 3/1 ·
tools/mod 0/0 · search/mod 0/0 · search/fetcher 10/7 · render 1/1 · router 4/2 · transformers 31/6. No `match` on a
kind/string tag chooses behaviour: the two tables (`VERBS`, `ENVELOPES`) and the format list are data, and the
remaining matches are on `Option`/`Result`/serde `Value` shapes.

**Seams left unimplemented** (each names its v1 `file:line` in place): `CdpTransport`/`BrowserCore`/`EventSink` —
the Chromium process and JSON-RPC pipe, v1 `cdp.py:219-504,422-440`, Chromium/CDP lane (decisions 55-56, no wave
number owns it) · `Pool::lease` — v1 `pool.py:96-143` thread + waiters, same lane · `PageBridge` — v1
`PageSession`'s CDP calls and the `_…_JS` probes, same lane · `ViewSurface` — v1 `tabs.py:358-376` broadcast, the
W2 broadcasting seam (fork 25, row filed for that lane) · `ProviderHttp`/`DdgSearch`/`DdgImages` — provider HTTP,
the providers pass · `Embedder`/`RouterStore` — the memory/vector pass · `Launcher` CLOEXEC detail — needs `libc`
(fork 26).

**Provenance audit run this pass** (scripts `/tmp/w3audit2.ts`, `/tmp/w3spot2.ts`, `/tmp/w3fix.ts`): 366
`file.py:NNN` citations extracted from `src/tools/**`, **0 unresolved, 0 out of range** against the pinned tip; 62
citations were re-derived from the tip's own def index (wrong line, right file) and 80 bare `tabs.py`/`fetcher.py`
citations were qualified to `tools/browser/…` / `tools/search/…` because `backend/api/actions/browser/tabs.py`
shares the name. 179 name-plus-range pairs checked: 140 name lands inside the cited range, 8 off by one line, 31
are Rust-side renames (fork 29) or the divergences below.

**Divergences from tip, recorded not hidden** (forks 33-34): `browser/session.rs` carries 10 constants that do not
exist at any v1 tip (`SCROLL_LIMIT`, `SECTION_LIMIT`, `MAX_TEXT`, `WAIT_AFTER_CLICK`, `AX_LIMIT`, `AX_DEPTH`,
`MAX_STEPS`, `PARK`, `MIN_SETTLE`, `MAX_SETTLE`) and types `PAST_REFUSAL` as a float where tip has a verb frozenset
(`session.py:49`); `tabs.rs` `GONE`/`LOADED` are message sentinels where tip has event-name frozensets
(`tabs.py:59-60`). Corrected to tip this pass: `PARK_POLL` 5.0→0.25, `INFO_TIMEOUT` 3.0→5.0, `KEY_DOWNS` to
tip's two events. A corrective pass must re-derive `PageSession::read/find/click/style` timing from `session.py:29-49`
before the browser runs for real.

**Gate, run 9 Dec 15:20:18-15:20:25 from `rust/` with `~/.cargo/bin` (rustc 1.99.1), one cargo at a time:**
1. `cargo fmt --all -- --check` exit **0** (0 s).
2. `cargo clippy --all-targets -- -D warnings` exit **101** in 5 s — 6 `error[…]`, every one in another lane's files:
   `src/http/turns.rs:25,381,432`, `src/http/endpoints/threads.rs:2`, `src/http/endpoints/tool_calls.rs:105,146`.
3. `cargo check --all-targets` exit **101** in 2 s — the same 6 (2 × E0432 `TurnBlock` unresolved, 3 × E0560 and
   1 × E0026 `turn_id` on `DelegateRef`/`message::Message`).

Not W3's to fix: they come from the dto lane's uncommitted `M` files (`dto/response/threads.rs`,
`dto/contract/chip.rs`, `dto/contract/message.rs`, `dto/query/mod.rs`, `dto/query/threads.rs`,
`models/tool_calls.rs`, `models/transcript.rs`, changed ~14:39, after W3's last green pass). The boundary forbids
editing them. A plain `cargo check` also ICEd (`verify_ich.rs:82` unstable fingerprints) until `CARGO_INCREMENTAL=0`.
**Proof W3's module is clean:** the whole crate was copied to `/tmp/w3check` with those seven files reverted to
`HEAD` — `pub mod tools;` live and all 4,208 lines of `src/tools/**` compiled: `cargo check --all-targets` exit **0**
(0 diagnostics) and `cargo clippy --all-targets -- -D warnings` exit **0** (3.87 s, 0 warnings).

## What W4 measures, at tip (measured 9 Dec 15:55, `find backend/capabilities -name '*.py' | xargs wc -l`)

The pinned worktree `/Users/dylangrech/dev/chalie-v1tip` is checked out at **`8e038a95`** (verified with
`git rev-parse HEAD`). `git diff --stat 3e356f5d HEAD -- backend/capabilities` is **empty** — every file here is
identical at both refs, so these are the pinned counts. **5,419 over 24 files — the row's number is right**
(the task brief's "believed 24 / 5,419" is confirmed, not repeated).

| file | lines | v1 role |
|---|---|---|
| `capabilities/__init__.py` | 72 | `load_capabilities()` — directory scan + manifest `entry_class` + process-lifetime singleton |
| `capabilities/base.py` | **232** | `AbstractCapability(ABC)` — **9 abstractmethods**, credential helpers. **Already ported by W1** as `agent/capability.rs:282-377` |
| `capabilities/contact_resolver.py` | 101 | name/email → contact resolution shared by the mail handlers |
| `home_capability/__init__.py` | 0 | — |
| `home_capability/ha_rest_handler.py` | 153 | Home Assistant REST: states, services, camera stream URL |
| `home_capability/ha_ws_handler.py` | 167 | Home Assistant WebSocket: auth, subscribe, event pump |
| `home_capability/capability.py` | 240 | `HomeAssistantCapability` — four-phase pipeline + tools |
| `imessage_capability/__init__.py` | 0 | — |
| `imessage_capability/availability.py` | 15 | macOS-only guard (`unavailable_reason`) |
| `imessage_capability/capability.py` | 237 | `IMessageCapability` — sqlite chat read, monitor, tools |
| `telegram_capability/__init__.py` | 0 | — |
| `telegram_capability/bot_api.py` | 75 | Bot API HTTP wrapper (long poll, send, getUpdates) |
| `telegram_capability/reply_wait.py` | 199 | the wait-for-a-reply table (`_waiters`, timeouts, code matching) |
| `telegram_capability/capability.py` | 314 | `TelegramCapability` — setup-code pairing, monitor, tools |
| `ubiquiti_capability/__init__.py` | 0 | — |
| `ubiquiti_capability/unifi_rest_handler.py` | 371 | UniFi API login (CSRF cookie), sites, clients, devices, blocks |
| `ubiquiti_capability/capability.py` | 324 | `UbiquitiCapability` — network presence, monitor, tools |
| `mail_capability/__init__.py` | 1 | — |
| `mail_capability/email_triage.py` | 74 | rule table that labels an email (urgent / newsletters / promo / …) |
| `mail_capability/providers.py` | 145 | Gmail/Outlook/ICloud provider presets + autodiscovery |
| `mail_capability/imap_handler.py` | **569** | IMAP4rev1 client: login, folders, fetch, search, store, append |
| `mail_capability/caldav_handler.py` | **745** | CalDAV: PROPFIND/REPORT, ICS parse, event create/update/delete |
| `mail_capability/carddav_handler.py` | 340 | CardDAV: addressbook query, VCF parse, contact create |
| `mail_capability/capability.py` | **1,045** | `MailCapability` — the largest capability in v1: setup, monitor, 20+ tools |
| **total** | **5,419 / 24 files** | |

Package subtotals (root 405 · `home_capability/` 560 · `imessage_capability/` 252 · `telegram_capability/` 588 ·
`ubiquiti_capability/` 695 · `mail_capability/` 2,919). `mail_capability/` alone is **53.9%** of the wave; the six
packages are 5,014 of the 5,419.

## W4 landed state (measured 10 Dec, `find src/capabilities -name '*.rs' | xargs wc -l`)

| Rust file | lines | v1 py | tests |
| --- | --- | --- | --- |
| `capabilities/base.rs` | 308 | `base.py` 232 (half already in `agent/capability.rs`) | 4 |
| `capabilities/ports.rs` | 429 | the seam types every package's I/O sits behind | 2 |
| `capabilities/contact_resolver.rs` | 179 | 101 | 4 |
| `capabilities/home/mod.rs` | 1024 | 560 | 7 |
| `capabilities/imessage/mod.rs` | 818 | 252 | 15 |
| `capabilities/telegram/mod.rs` | 1090 | 588 | 9 |
| `capabilities/ubiquiti/rest.rs` | 968 | `unifi_rest_handler.py` 371 | 4 |
| `capabilities/ubiquiti/mod.rs` | 926 | `capability.py` 324 | 5 |
| `capabilities/mod.rs` | 348 | `__init__.py` discovery loop + `Seams` | 2 |

Landed: 5 of 6 packages — the whole tree measures **6,090 Rust lines / 51 inline tests**, gates green at `1529ecf4`+.
Left: `mail_capability/` — 2,919 py lines, 53.9% of the wave, staged in four gated commits:
providers+triage (219) → carddav+caldav (1,085) → imap_handler (569) → capability.py (1,045).
Two agents died on this lane; the third pass is in-house, one stage per commit.

Unplugged, visibly: `PromptedCode` is `NoCode` until the messaging layer reaches the registry,
so a 2FA-required UniFi sign-in ends on v1's `_CANCELLED` line; `Console.origin` and
`Console.stop` are `None` because `dispatch` hands an empty kwargs map (`agent/capability.rs:180`)
— the turn-loop pass owns that wiring. v1's `logger.info` lines in `configure` have no sink yet
(JSON-lines logger is a parked row).

Deliberate forks, for `agent-style-forks.md`: (1) an unreadable `ubiquiti:session` row is reported
and dropped, where v1 raises out of `connect` and discovery skips the package; (2) session cookies
are sorted before joining, v1 walks its jar in insertion order; (3) `ports::Method` grew `Put`
(uniFi `PUT` on wlanconf / portforward / trafficrules); (4) `base::Field` carries v1's `enum` and
`default` parameter keys, which `string_fields` did not; (5) Ubiquiti's `verify_ssl` defaults
**off** (`capability.py:100`) while home's defaults on — the two helpers are not shared because
v1's are not the same.

## W4 stage 1: mail, the half with no I/O

| file | lines | tests | v1 source |
| --- | --- | --- | --- |
| `src/capabilities/mail/email.rs` | 147 | 5 | `utils/email_utils.py` (28) |
| `src/capabilities/mail/providers.rs` | 352 | 7 | `mail_capability/providers.py` (145) |
| `src/capabilities/mail/triage.rs` | 290 | 8 | `mail_capability/email_triage.py` (74) |
| `src/capabilities/mail/mod.rs` | 19 | 0 | — |

`mod mail;` is declared in `capabilities/mod.rs` and its surface re-exported, so the crate
compiles while the capability body is still to come; `wired_packages()` does not list mail yet.

No `regex` crate was added for `Email.validate`. v1's expression (`email_utils.py:5-9`) is
written out instead: `atext` local part, one `@`, then 2..n labels of 1..=63 chars, alnum at
both ends. Every accept/reject row was checked against v1's own expression run in python —
it accepts `x@a-b.com` and `x@123.456`, rejects `a@b@c.com`, `dylan@icloud`, `dylan@icloud.com.`.
The first pass missed `.` in the local-part class; the oracle caught it.

Triage reuses `tools::search::Embedder` rather than opening a second embedding seam. The three
anchors are embedded once and cached; a failed embed leaves the cache empty — what v1's
propagating exception leaves `_anchor_cache` as (`email_triage.py:32`) — and the seam reports
"no opinion", which is a fork: v1 has no such arm, the failure escapes `classify_email`.

## The unit suite had been broken since `1529ecf4`

`cargo test --lib` had never run end to end — the lane gate is fmt, clippy and check, and none
of the three runs the tests. The suite hung, and behind the hang two tests asserted the wrong
thing.

1. `contact_resolver.rs` — `parse_contact_row(&rows.lock().unwrap()[0].0,
   &rows.lock().unwrap()[0].1)`: two guards on one std mutex in one expression. Temporaries
   live to the end of the statement and std mutexes are not reentrant, so the test deadlocked
   and the whole suite blocked on it.
2. `imessage` — asserted the configure error carried AppleScript's raw `denied`. v1
   (`capability.py:144-152`) puts the *mapped* reason in the config error, so the text is the
   automation hint. The Rust was right, the test was wrong.
3. `ubiquiti::rest` — the fake console carried a trailing slash on its url. v1 strips it when
   reading the credential (`capability.py:77`), so `Session.made_with` (`:59-61`) dropped the
   stored session and the 401-retry path under test never ran. Again the Rust was right.

Now 71 passed / 0 failed in 0.53s. Proposal for the gate law: add `cargo test --lib` as a
fourth sequential step. `check --all-targets` compiles the tests but proves nothing about what
they do; all three of these failures were invisible to the current gate.

## W4 stage 2a — vCard reader (`mail/vcard.rs`)

- D25 ruled in-house, no crate: Cargo.lock (400 pkgs) parses no vCard/ICS/XML, and `roxmltree`
  would only serve DAV REPORT bodies. The language v1 leans on is written out instead.
- The spec was probed, not guessed: `python3 -m venv /tmp/vobj && /tmp/vobj/bin/pip install
  vobject` gives a live oracle (0.9.12; v1 pins `>=0.9.7`, `backend/pyproject.toml:58`).
  Worth repeating for stage 2b — the same vobject reads ICS.
- Four behaviours that were WRONG as guesses and are now pinned by tests: `readOne` ignores a
  second card rather than refusing it; a line sitting before `BEGIN:VCARD` outranks the card
  under it; one malformed line loses the whole card (`ParseError`); `EMAIL: ` indexes one
  blank e-mail because vobject never trims the line.
- Quoted-printable: `=_` is a literal underscore (Python's codec, not the MIME header rule);
  `ENCODING=QUOTED-PRINTABLE` matches by exact case; charset precedence is ENCODING leftover,
  then CHARSET, then UTF-8; a byte the charset refuses costs the card.
- 39 mail tests, suite 90/90, fmt/check/clippy green.

## W4 stage 2b — one line grammar for vCard and iCalendar (`mail/lines.rs`)

- RFC 6350 §3 and RFC 5545 §3.4 are the same text: `NAME;PARAM=value` content lines, folded
  with a leading space or tab, wrapped in `BEGIN:`/`END:` components. v1 reads cards with
  `vobject` and events with `icalendar` — two libraries, one grammar. So the grammar is
  written once in `mail/lines.rs` and both readers sit on it.
- What moved out of `vcard.rs` (747 → 439 lines): `unfold`, the name/parameter runs,
  v2.1 quoted-printable and charset decoding, `split_structured`, `LineError`. What stays is
  only-a-card: `VCard`, `FN`/`N`/`ORG`/`EMAIL`/`TEL` semantics, `contact_profile`, `parse_vcard`.
- Two object-selection policies, on purpose, not two parsers:
  `read_one` stops at the end of the first object because `vobject.readOne` does — a second
  card is never seen, so garbage after it cannot cost a contact (`base.py:1290`).
  `read_stream` reads every component because v1 walks `icalendar.Calendar().walk()`
  (`caldav_handler.py:233`), where a bad line legitimately loses the event set.
- `VCardError` is gone; one `LineError` says why a stream yields nothing. vobject and
  icalendar both raise out of the line parser, so the two error sets were the same set.
- `Component`, `Stream`, `read_stream`, `LineError`, `Property` are re-exported at the
  capability boundary — the CardDAV/CalDAV wire layer that follows is their first consumer.
- One test expectation was wrong rather than the code: `"Grech\;Ann;;"` carries two
  unescaped separators, so it splits into three fields, not four. Python's own split agrees.
- 97 passed / 0 failed. fmt / clippy -D warnings / check --all-targets green, zero warnings.

## W4 stage 2c — two stream policies over one grammar (`lines::scan`)

- iCalendar is read by `icalendar`, not `vobject` (`caldav_handler.py:229`, pins
  `icalendar>=5.0.0` at `backend/pyproject.toml:56`; v1 has no lockfile, so the oracle used
  was icalendar 7.3.3 in a throwaway venv at `/tmp/ical`). Its line grammar is the same as
  vobject's; its stream policy is not. `lines::scan` therefore takes a `StreamPolicy`
  (four explicit enums, no flags) with two named readers: `read_stream` = VOBJECT,
  `read_calendar_stream` = ICALENDAR.
- Four icalendar behaviours, all probed, all wrong as guesses:
  1. an unparseable line inside a component is skipped (`GARBAGE`, `F N:x`, `X_Y:z` all
     survive); outside a component the same line raises
     (`Content line could not be parsed into parts: 'GARBAGE': Invalid content line`);
  2. a line that parses fine outside a component still raises —
     `Property "X-FOO" does not have a parent component`;
  3. `END:VTODO` while a `VEVENT` is open closes the `VEVENT` and carries on;
  4. exactly one top-level component: none → `Found no components where exactly one is
     required`, two → `Found multiple components where only one is allowed`.
- vobject, re-probed, raises for a bad line anywhere (`At line 1: Failed to parse line:
  GARBAGE`), so the strict reader loses the text at the top level too. My first draft of the
  test asserted the opposite; the probe said otherwise and the test was corrected.
- Event-field semantics for stage 2d, probed and recorded now so the reader is not guessed:
  `DTSTART:20260202` is a **date** with no `VALUE=DATE` needed → `all_day`; `TZID=Not/AZone`
  yields a naive datetime, which v1's `parse_utc` (`services/time_utils.py:25-29`) reads as
  UTC, so an unresolvable zone silently becomes UTC; a naive `DTSTART:20260505T080000`
  likewise; a broken `DTSTART` is not a parse failure of the text but a broken property, and
  reading `.dt` raises, so only that event is lost (ingest catches per event, `:196-201`).
- Text properties are unescaped by icalendar: `\,`→`,`, `\;`→`;`, `\N`→newline, `\\`→`\`,
  while `\"` and an unknown `\q` are left alone; `vCalAddress` unescapes too. v1 reads them
  with `str(prop)`, so the Rust reader must unescape the same way.
- Two divergences worth naming rather than reproducing: a duplicate text property makes icalendar
  hand back a list, so v1's `str(summary)` is literally `[vText(b'first'), vText(b'second')]`;
  and `RRULE` goes out through `to_ical()`, a re-serialisation of the parsed value. Both are
  serialisation artefacts of the library, recorded in `agent-style-forks.md`, Rust keeps the
  first value and the raw value text.
- Date substrate decided without a new crate: `laravel::time` re-exports jiff 1.1.0 built with
  `tzdb-bundle-always` (`laravel-rust-core-0.2.0/Cargo.toml:135-140`), so TZID resolution is
  compiled into the binary — no `/usr/share/zoneinfo` dependency. Cargo.lock does carry two
  jiff copies (0.2.46 and 1.1.0), which is a separate tidy-up.
- 103 passed / 0 failed. fmt / clippy -D warnings / check --all-targets green.
