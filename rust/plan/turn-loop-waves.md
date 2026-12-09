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
| W2 | the step loop itself: `_step()` recursion → `loop`, the `_waiters` table, cancellation, the message processor's coordination mesh | `message_processor.py` + 15 services it drives | ~1,627 + | not started |
| W3 | the 16 `tools/` — browser (cdp/pool/tabs/session/screencast), search (router/fetcher/render/transformers), image_preview, image_search | 16 | 3,165 | not started |
| W4 | the 24 `capabilities/` — base + the six device/mail/home/network capability packages | 24 | 5,419 | not started |
| W5 | the 74 `abilities/` user-facing tools, artifact family last (it moves at tip, register E row 66) | 74 | 13,397 | not started |

W3–W5 land only after W2 can drive them; W4 and W5 depend on passes 5–8 (queues, broadcasting, providers, memory) for their effects.

## Lane discipline for this pass
Owns `rust/src/agent/**`, `rust/src/abilities/**`, `rust/src/capabilities/**`, `rust/src/tools/**`, and one line in `rust/src/lib.rs` (`pub mod agent;`). **Not** `rust/src/routes.rs`, `rust/src/http/**`, `rust/src/dto/**`, `rust/src/models/**`, `rust/database/migrations/**` — those belong to the artifacts lane (pass 15) and to me.

## Flagged for Dylan's review — do not block on these
Forks are in `agent-style-forks.md` (rows 1–10 as of 9 Dec 05:05). W1 residue:
- `_delegate.py` (2 abstractmethods, in decision 63's ABC list) **not ported** — carried into W2, where the recursion it serves exists.
- `_turn_handover_config.py` has **no Rust counterpart and needs none**: added `cb1bd7bd`, deleted `54800b0a` ("the turn's continuation note is gone"), and `54800b0a` is an ancestor of tip `3e356f5d`. Verified 9 Dec 05:05 that no plan file asks for it — an agent claimed this file listed it; it never did. The only mentions anywhere are `upstream-commits.md` (the delete, correct) and `corrections-reversed.md` (a test-count note).
- Eight **injected seams** stand in for v1 collaborators whose subsystems are later passes: `CapabilitySource` (capabilities table), `ManifestSource`, `CredentialStore` (vault), `LocalTime` (TimeFormatterService), `TurnToolCalls` (tool_call rows), `LateReplies` + `AgentLookup` (agents tables), `McpProxy`. Surrounding logic is real; only the dependency is absent. These get real impls in passes 4–8 and W2, not stubs.
