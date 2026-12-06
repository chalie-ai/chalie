SOURCE: monolith §10 + §10.1 504-559, §12.8 728-744, §13 1248-1261, §14 1262-1275, §16 + §16.1-16.2 1414-1438, via decisions.md; EDITED: consequence column telegraphed to what it gates; statuses, dates, numbers and every open sub-question kept verbatim; row 28 new 5 Dec evening
LOAD-WITH: none — self-contained. Full reasoning per row is in the chunk named in its consequence; status-change log is in state.md.

# DECISIONS — 30 rows. Status as of 6 Dec 2026. Readable with nothing else loaded.

Answer order (§10.1, by dependency not number): 6 · 18 · 8 · 7 · 19 · 17 · 10 · 9 · 4 · 11 · 16 · 14 · 15 · 12 · 13 · 21 · 22 · 23 · 24, then 20, 25, 26, 27, 28, 29, 30 raised later.
Pass 1A, pass 1B and pass 2 are all unblocked as of 6 Dec: the two schema questions that gated the ORM are closed (29 surrogate key, 30 bookkeeping trio) and **21 is deferred by design** — still live on this machine, now by choice.
**8 is still OPEN.** A line written here on 6 Dec morning claimed "8 is answered": that was **false**, no answer was ever received — the question turn crashed. Row 8 stands, and it is still the head of the desktop chain: it gates 7, the broadcast driver, and what "alive" means in §12.9 → corrections.md.

| # | status | decision | consequence | blocked-by |
|---|---|---|---|---|
| 1 | **LOCKED** 2 Dec | Engine **B — stay on SQLite**, over the recommended C | FTS5 + `vec0` stay raw SQL; single-file DB a hard v2 requirement; passes 8+9 stay ports, not re-designs; revisit if raw SQL becomes unmaintainable — cheap before pass 9 → database.md | spike 0a (closed) |
| 2 | **LOCKED** 2 Dec | `master_account` → `users` | auth goes native, no custom guard; `2026_12_02_000100_create_identity_tables.rs` creates `users` directly, no rename step | 19 → one-row table |
| 3 | **LOCKED** 2 Dec | Wire contract **RESTful now**, in pass 1 | path→path→handler mapping; pass-1 test behavioural, not path identity; chat/Brain/wrapper clients change in the same pass; the `-1` create sentinel deleted; **no compatibility shim** → api.md | 4 closed |
| 4 | **CLOSED** 5 Dec — "Lose Swagger" | Swagger: regenerate out of band, or lose it | the OpenAPI catalogue the `Endpoint` base generates dies in v2; SPA contract = hand-maintained types + tests; one task off pass 2 | — |
| 5 | **SUPERSEDED by 10** | keep the bundles, or move v2 to Inertia | restated with facts as 10; closes when 10 is locked | 10 |
| 6 | **ANSWERED** 4 Dec (spike 0a) — YES | does `vec0` load through Laravel's SQLite driver at all? | YES — static linking, `sqlite3_auto_extension(sqlite3_vec_init)`: no shared library, no `load_extension`, no `dlopen`; the signed-`.app` half mooted twice over by 12 → spike-0a.md | 12 deferred |
| 7 | **OPEN** | Tauri sidecar, or keep the `curl \| bash` installer | `install.rs`, `server.rs`, `watcher.rs`, `commands.rs`, `tauri.conf.json`; installer survival; pidfile contract; desktop/TLS contradiction; **the real fork is one process vs a process set** → desktop.md | **8** |
| 8 | **OPEN — head of the chain** | single process forever, or server + queue worker (+ Reverb)? | the 13 process-global rows of §12.4, the broadcast driver, 7, and what "alive" means in §12.9; pushes to a second process *and a second file* | — |
| 9 | **OPEN** | does `/ws/browser/<tab_id>` survive into v2? | whether an undocumented raw-Axum WebSocket upgrade route must exist; the only NO-FIT realtime item → desktop.md | spike 0b |
| 10 | **OPEN** — answered "keep the Vue SPA", awaiting Dylan's lock (closes 5) | keep the SPA, or go Inertia | who owns the six static routes; does `brain` get a later Inertia pass (~4k LOC, not pass 1B) → frontend.md | — |
| 11 | **OPEN** | who owns the five message transports, **5,419 lines** | a pass-11+ row; the HA permanently-connected inbound socket is neither a queue job nor a schedule → channels-media.md | — |
| 12 | **DEFERRED** 5 Dec "Later", beyond v2 | desktop signing + updates — Developer ID, notarisation, entitlements, updater, single-instance guard — or keep ad-hoc-signing | ships as v1 does: ad-hoc signed, hardened runtime off, no updater, no notarisation; spike 1 reduces to sidecar process model + pidfile/health contract (7) | — |
| 13 | **DEFERRED** 5 Dec "Later" → **v2.1** | Windows and Linux in v2, or stated as v2.1? | zero code paths + five Unix-only assumptions stay Unix-only; §12.13's real gate — one `CHALIE_HOME` variable + `src/config/filesystem.rs` replacing 39 path classmethods — deferred with them → config-identity.md | — |
| 14 | **OPEN** | OCR in v2: RapidOCR PP-OCR (det → cls → rec) over raw `ort`, or a Python sidecar for OCR alone | a sidecar must be shipped, signed and notarised too; no maintained Rust equivalent, the geometry lives inside the Python library → channels-media.md | 12 deferred |

Rows 15-30 (`strata.py`, the provider layer, `deployment_domain`, the upgrade model, single-user, the deleted FTS/vec companions, MCP, the policy seed, freshness, the seeder, backups, safe-keep scope, the agent files, the composite-key precedent, the dead bookkeeping trio) → decisions-15-28.md
