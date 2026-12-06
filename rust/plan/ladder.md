# Iteration Ladder — passes, spikes, and what pass 1A must contain
LOAD-WHEN: you are starting or closing a pass, or deciding what the next commit under `rust/` is
RELATED: decisions.md, database.md, api.md, spike-0a.md, state.md
SOURCE: §8 (465-488), §12.7 (719-727), §12.21 (1080-1085), §16.5 (1452-1462)

| pass | scope | done when |
|---|---|---|
| **1** *(current)* | `rust/` + the plan. Migrations and the REST-shaped API skeleton | §6.6 and §7.7 both green → database.md, api.md |
| **0** *(spike, in parallel with pass 1 — de-risks option B)* | **two spikes now, not one** (§12.7): **0a** `vec0` through Laravel's SQLite driver; **0b** a raw Axum WebSocket upgrade route coexisting with Laravel's router and middleware. 0a was scoped to the four lanes read in production (`memory_map_cues_vec`, `scheduled_items_vec`, `data_graph_key_vec`, `data_graph_value_vec`) plus one write path, and had a third leg reproducing the `ALTER TABLE` form that triggers `"no such module: vec0"` in `backend/migrations/connection.py` — `backend/schema.sql` has **zero** `CREATE TRIGGER`, so that reproducer was TBD | 0a: **CLOSED 4 Dec**, `vec0` loads statically → spike-0a.md. 0b open: reopens pass 6, or we drop the browser hand-off from v2 |
| 2 | Models + query layer: one model per table, typed relationships, policies replacing `policy` table reads where they are Laravel-native | handlers read models, not raw SQL |
| 3 | Auth: `users` model, guards, sealed-vault middleware, wrapper tokens | login/logout/session survive a restart |
| 4 | Config, container bindings, logging, config files replacing `runtime_config` | app boots and self-reports on `/health` — **but see the amendment below: `/health` and `/ready` are pass-1 surface** |
| 5 | Queues + scheduler: cron poller, background jobs, `#[schedule::tasks]` | a scheduled prompt fires on time |
| 6 | Broadcasting + Reverb replacing `/ws`; browser hand-off as a raw WS route | the chat renders live tool frames from Reverb → desktop.md |
| 7 | HTTP client + provider layer — **Anthropic / OpenAI / Gemini / Ollama**. ~~Strata~~ removed: `strata.py` raises `ImportError` on import, is untracked, and is new since base (decision 15). Recommend its own pass behind a `ProviderClient` trait, per decision 16 | a turn completes end to end → python-surface.md §12.16 |
| 8 | Memory, search and vectors on SQLite — **port, not retire**. Four live vector lanes and two live FTS tables after decision 20 deleted the dead three | recall works → memory-search.md |
| ~~9~~ | **DELETED by decision 26** (Dylan 5 Dec: "we dont create the backup, users deal with that"; amended 6 Dec — no restore product, no pinned per-release artifact, no pre-DDL safe-keep). Nothing left in this scope | n/a → decisions-15-28.md #26 #27 |
| 10 | Move out of `rust/`, cut over, bump `VERSION` to **2.0.0** | Chalie runs on Rust |
| 11-13 | **Not created yet.** Three scopes have no row at all: the desktop/Tauri sidecar story (decision 7), the five message transports and the HA inbound socket (decision 11), the local AI stack (voice in/out, vision, embeddings on onnxruntime) | created once those decisions are answered |
| **14** *(catch-up)* | **Merge `origin/rc-1.4.0` forward from `cf9fa264` to its tip** — re-measured 6 Dec 22:10: **29 commits, 368 files, +8,393 / −41,607**, `VERSION` 1.4.1 → **1.4.3**. Base pin was recorded for exactly this (decision 33). Dominant conflict zone: the memory store rewrite (`f64cc67b`, `696d157a`, `4eb98d51`, `bba8cdac`) which deletes the fact/episode stores pass 8 mirrors | every Rust pass reflects live v1 behaviour, not 1.4.1's → upstream-drift.md |

## Amendments to the ladder (§12, 3 Dec)
- Pass 0 is two spikes; both are **verified absences** in the 65-page docs corpus, not guesses → spike-0a.md, desktop.md.
- Pass 4's "self-reports on `/health`" understates it: `/health` **and `/ready`** are a wire contract with the shipping desktop app, so they are **pass-1 surface**, not a pass-4 nice-to-have → desktop.md §12.9.
- **A fourth unowned scope — the harness the ladder assumes exists.** There is no green Rust test gate to port onto and no green Python one to port *from*: no CI job runs the 821 tests. The Rust gate (`cargo fmt`, `clippy -- -D warnings`, `cargo test`, coverage, a per-platform install-verify for the shipped binary) is **authored from scratch** and must exist the day the first file lands under `rust/`, or pass 2 onward is unverifiable → python-surface.md §12.17.
- Passes 11-13 blocked on 7, 11 and the local-AI scope; none blocks pass 1 → decisions.md.

## Corrections to the ladder from the provider audit (§12.21)
- Pass 7's row named a provider that does not exist: ~~Strata~~. `strata.py` raises `ImportError` on import, is untracked in the working tree, and is **new since our base** — so it arrives on the first port-forward merge. Decision 15 must be settled before that merge; pass 7 should not advertise it meanwhile → decisions.md #15.
- **No binary-asset inventory exists anywhere.** Roughly **1.4 GB** of ONNX models must be placed in a desktop install; `install.sh:481-498` pins no checksums for them while `onnx_inference_service.py:250-262` pins some. A sidecar decision (7) that never mentions model weights has decided nothing about bundle size or first-run latency → desktop.md.
- The voice path has an unnamed client-visible contract: a **503 with `Retry-After: 3`** when the model is not loaded. §7 does not name it → api.md.

## Pass 1A opens — what the first commits must contain (§16.5)
With 18 locked and spike 0a closed, the first code under `rust/` is the project skeleton and the initial migration, ordered by what gates what:
1. **`rust-toolchain.toml` pinning ≥1.99.** Measured 5 Dec: `cargo 1.96.0` / `rustc 1.96.0`, and `rustup toolchain list` shows only `stable-aarch64-apple-darwin`. `laravel-rust 0.2.0` and its 21 sub-crates declare `rust-version = 1.99`, so cargo refuses the build outright. Either install a 1.99 toolchain or every build carries `--ignore-rust-version`. Lands with the first file, not after → spike-0a.md §15.6.
2. **The gate before the code.** `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`. §12.17 measured **42,013** lines of Python tests and **zero** machine-enforced gates; the Rust side must not inherit that → python-surface.md §12.17.
3. **Initial migration.** 37 real tables from `backend/schema.sql`, plus the **2 live FTS5** (`data_graph_fts:722`, `memory_graph_fts:746`) and the **4 live vec0 lanes** (`scheduled_items_vec:311`, `data_graph_key_vec:728`, `data_graph_value_vec:729`, `memory_map_cues_vec:771`) — decision 20 removed the other three. Integer PKs preserved on every table a companion keys off; explicit `rowid` on the TEXT-keyed ones, because it is the join key no column carries → memory-search.md §12.19 fact 3.
4. **Seeders, in the Laravel shape.** Versioned, and able to re-tighten an existing row — the property `PolicyManager.apply_seed()` never had. Policy rows minus the deleted lanes, plus `settings` defaults. Decision 25 (auth'd ingress, loopback by default) is a runtime contract, not a seeder blocker, and stays queued → security-mcp.md.
5. **No triggers in the migration.** `grep -c 'CREATE TRIGGER' backend/schema.sql` returns zero; FTS/vector sync is application code. Adding triggers in v2 would be a silent behaviour change, so it stays a deliberate decision → memory-search.md.
- Two build-shape facts from spike 0a bind the migration as written: virtual tables (`fts5`, `vec0`) *were* created inside the migration transaction cleanly, so the earlier "must run outside a transaction" claim is withdrawn; and any later column change must use the `schema().alter().table()` builder form, because `change()` inside a table closure emits MySQL `ALTER TABLE … CHANGE` and fails with a syntax error → spike-0a.md §15.2, §15.7.
