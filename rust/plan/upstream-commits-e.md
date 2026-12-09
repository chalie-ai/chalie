# Upstream commit register E — 08 Dec 22:05 → 08 Dec 23:58 (rows 62–66 of 66)
LOAD-WHEN: pass 14, pass 16, or when the thread/turn/step vocabulary or the artifact page shape needs its origin commit.
RELATED: upstream-commits-d.md (rows 37–61), upstream-drift.md, ladder.md pass 14 + 16, decisions-15-28.md #62
MEASURED: 2026-12-08 23:58. `git fetch origin rc-1.4.0` → tip **`3e356f5d`**. `git rev-list --count cf9fa264..origin/rc-1.4.0` = **66** (was 61 at `d700ec8c`, 54 at `d190e1e4`, 36 at `ffa7f4fb`). Upstream has moved **5 times in one day of porting**. `VERSION` **still 1.4.3**. Read base for all porting is now a **detached worktree: `~/dev/chalie-v1tip` @ `3e356f5d`** — `~/dev/chalie-rust/backend/` is the **base `cf9fa264`**, 322 files / +5,783 / −38,928 away from tip, and must not be read as reference. `~/dev/chalie` sits on the stale local `rc-1.4.0` (`8d807e85`, 1 ahead / 92 behind) — do not read either.

## Register

| # | commit | what changed | port impact |
|---|---|---|---|
| 62 | `262279a8` | **`turn_id` → `thread_id` across the whole wire.** Every API, live frame and response field that carried a thread's id under the name `turn_id`: thread list, thread read, settings, archive, rename, project, read, queue edit, turn executions, subagents (`spawned_in_thread` too), the subagent reference on tool calls, ask and permission origins, every live update frame. Thread messages no longer repeat the thread id on every row. `turn_id` is **left free for a turn**. FE tests renamed; tests replaying no reported bug removed; chat + Brain bundles rebuilt. | **Highest-impact row in this register for pass 16.** Ours: 144 `turn_id` sites in `rust/src`, 19 `thread_id`. Decision 62 applies the rename before the turn loop lands. Any turn-loop code written against the old name is rework. |
| 63 | `a45b5071` | **The vocabulary, defined:** *thread* = a session — the chat thread, a subagent or a schedule; *turn* = one message and all the work until the model stops answering it; *step* = one output or tool call. Thread ids are named `thread_id`. | Adopt verbatim as the Rust type and field vocabulary for pass 16: `Thread` / `Turn` / `Step`. This is a naming contract, not a behaviour change. |
| 64 | `bbccfbeb` | Icon font: every chat and Brain glyph is one subset icon font downloaded once, replacing per-element inline SVG. Stop/pause/play keep filled shapes; the plan card's running task spins the loader. FE-only, bundles rebuilt. | **Pass 15/16 frontend only** — no backend surface. Bundled-font subsetting is a build step; note it for the desktop/packaging pass, nothing to port in Rust. |
| 65 | `95a07d3f` | Phone-width artifact actions: Copy link / Open / Delete / Share become icon-only so all four fit (the row needed 443px on a 390px screen); names kept as accessible labels; tablet/desktop unchanged. | FE-only. Reinforces decision 57 (the artifact is a rendered user surface) and the responsive requirement in row 66. |
| 66 | `3e356f5d` | A **new artifact starts from Bootstrap's standard starter page** — viewport meta, Bootstrap 5.3.9 CSS+JS from the official CDN, Open Sans — and the artifact helper is told pages must be **responsive**. Pre-existing artifacts keep their own layout. | **Pass 16 tool-layer prompt text.** The `artifact` ability's instruction string changes; v1's `assets/artifact_template.html` (16 lines in the ladder row) is superseded by a starter page. Our port must seed the new helper text, not the base one. CDN dependency: an artifact's CSS is fetched by the *browser at view time*, not bundled — flag whether v2 keeps the CDN or inlines it offline. |

## Standing correction to every register A–D
Every count in this file is a moving number measured by command at a stated minute. `git rev-list --count cf9fa264..origin/rc-1.4.0` is the only instrument; `VERSION` has been flat at 1.4.3 for all 66 commits and proves nothing.

## Drift register — 9 Dec 09:05, sixth move today

`origin/rc-1.4.0` tip moved `3e356f5d` → **`7c41a42b`**. Distance from base `cf9fa264` is now **70 commits**. Churn `3e356f5d..7c41a42b`: 69 files, +778 / −1193; **backend** 20 files, **+250 / −738**.

| commit | what it does | why it bites us |
|---|---|---|
| `9e0b4032` | a thread read returns **only the ids of its newest 5 turns**, paged in the DB, instead of every message of the thread paged afterwards (~2 ms for a 115-turn thread); each turn is then read by its own call loading only that turn's rows and its tool calls; every live update **names the turn it changed**; scroll-to-top pages 5 older turns | Our thread endpoints still carry the base-era read shape. Two thread routes are unimplemented, but `http/endpoints/threads*` and the turn serializers in `agent/turn.rs` + `context.rs` (wave 2) implement the *old* aggregate read. Pass 16 wave 3+ and P1 both owe this |
| `7c41a42b` | a turn read carries only the **fields of each tool call's arguments that its step's summary line names**, picked by the DB, and **no call results**; the full call is read only when its row is opened (1,046 KB → 622 KB, 41 → 34 ms); a rich card **names the tool call it renders** instead of embedding data, sharing one read with the opened row | `http/endpoints/tool_calls.rs` serialises the whole envelope today. This is a second, independent re-cut of the same read surface, one day after the `thinking` split (`aa177032`) |
| `e0b0e78a`, `a23822e8` | quote/reply rendering and light-theme popup styling; chat bundle rebuilt | frontend only (P15) |

Deleted upstream: `backend/tests/test_threads_turn_scope.py` (−58). They ship tests for the thread-scope reads we are porting — relevant to open decision **D11**.

Action: no v2 rebuild yet. Both wire re-cuts land on the **same subsystem wave 2 wrote yesterday**, so they get ported as one pass-16 wave-4 item rather than three separate chases. Registered on the artefact's drift line.
