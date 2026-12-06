# Corrections register — every claim this plan retracted, struck or superseded
LOAD-WHEN: before relying on a figure, capability claim or spec that a later audit reversed; before locking a decision.
RELATED: spike-0a.md, upgrade.md, frontend.md, desktop.md, api.md, python-surface.md, security-mcp.md, decisions.md, upstream-drift.md
SOURCE: retraction markers across §4-§16 of the monolith — grep for `~~`, withdrawn, wrong, correction, stale, no longer, superseded, reverses

## Withdrawn with `~~` in the source
| Was claimed | True now | Home |
|---|---|---|
| `2026_12_02_000600_create_search_tables.rs` "must run outside the migration transaction" | **withdrawn by §15.2**: FTS5 and `vec0` virtual tables were created inside a migration transaction without error, so the file may take `&mut AnyTransaction`; the non-transactional `&AnyConnection` shape stays available, chosen per migration by function signature, not by config | spike-0a.md, database.md |
| "SQLite will not create a virtual table inside a transaction" — blanket claim in §4 and §6.3 | **withdrawn**: not true of laravel-rust 0.2.0 over sqlx 0.9.1 with the bundled amalgamation; the transaction lever is chosen per migration by its function signature | spike-0a.md §15.2 |
| §6.3: virtual tables "not expressible in the builder at all *and SQLite will not create them inside a transaction*" | first half stands, second half withdrawn by §15.2. Stands regardless: preserve the `content=` external-content FTS setup and the `rowid` join discipline — `vec0` companions key on the source rowid, so every integer-PK table they hang off must keep `INTEGER PRIMARY KEY` and must never move to a uuid key | memory-search.md |
| Safe-keep justification: Laravel wraps each migration in a transaction and SQLite supports transactional DDL, except FTS5 and `vec0` virtual tables, which cannot be created inside one | **that reason is withdrawn by §15.2.** The safe-keep stays mandatory for a measured reason: when a migration fails every earlier migration stays applied and recorded, the one live file is left at a partially-built schema and nothing undoes them; a migration written with `&AnyConnection` does not roll back even its own writes (`fail_tx` left 0 rows, `fail_nontx` left 1) | upgrade.md §12.27 |
| Pass 7 row advertises the provider layer as "Anthropic / OpenAI / Gemini / Ollama / **Strata**" | **Strata struck**: `strata.py` raises `ImportError` on import, is untracked, and is new since our base (decision 15, §12.21) — it arrives on the first port-forward merge. Settle decision 15 before that merge; pass 7 must not advertise it meanwhile. Recommend its own pass behind a `ProviderClient` trait per decision 16 | ladder.md, decisions.md #15 #16 |
| The crate-pin fact, marked "agent-reported and not re-verified by me" | **now verified, and the reason is worse than reported**: `0.1.10-alpha.4`'s `sqlite-vec.c` `#include`s **four** files not in the published package and `cc -fsyntax-only` fails on the first. The `sqlite-vec =0.1.9` pin is correct, not cargo-cult | spike-0a.md §15.6 |

## Pointers — what this chunk no longer holds
Reversed by later measurement (the 22-row register) → corrections-reversed.md. Figures an audit re-measured against itself (§12.20) and the stale strings not to port → corrections-figures.md.
