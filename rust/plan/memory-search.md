# Memory, search and vectors — virtual tables, sync predicate, freshness hole
LOAD-WHEN: writing the initial migration's FTS5/`vec0` statements, pass 8's search design, spike 0a scope, or decision 20/24
RELATED: decisions.md #1 #6 #20 #24, spike-0a.md, database.md, upgrade.md, python-surface.md
SOURCE: §12.19 (1021-1056), §12.23 (1131-1150), §12.6 (711-718 — restored by hand, the split dropped it)

## Does the SQLite search decision (decision 1, option B) hold? Yes — and it is cheaper than assumed
- Verified at `cf9fa264` by reading the read and write sites directly rather than trusting the audit: the surface actually exercised in production is a fraction of what is declared.
- `backend/schema.sql` declares exactly **3 FTS5** (`episodes_fts:52`, `data_graph_fts:722`, `memory_graph_fts:746`) and **6 `vec0`** (`episodes_vec:309`, `scheduled_items_vec:311`, `lists_vec:312`, `data_graph_key_vec:728`, `data_graph_value_vec:729`, `memory_map_cues_vec:771`).
- Two more live **outside** the main schema and must not be swept into the initial migration: `file_index_fts` in `data/file_index.sqlite`, created at runtime by `services/file_index_service.py:27-35`; and `example_embeddings` in the search-tool provider asset db, a **build artefact** — `utils/generate_search_cache.py:40` drops and recreates it every run.

## Read map, per companion, verified by hand
| companion | read in production? | site |
|---|---|---|
| `memory_graph_fts` | **yes** | `models/memory_graph.py:161` — `WHERE memory_graph_fts MATCH ?` |
| `data_graph_fts` | **yes** | `models/data_graph.py:208` — `MATCH ? AND d.kind = ?` |
| `file_index_fts` | **yes** | `services/file_index_service.py:117` |
| `episodes_fts` | **no** | zero. Only `migrations/migration_013_rebuild_episodes_fts.py` and one test |
| `memory_map_cues_vec` | **yes** | `models/memory_map.py:194` — `v.embedding MATCH ? AND k = ?` |
| `scheduled_items_vec` | **yes** | `models/scheduled_item.py:140` |
| `data_graph_key_vec`, `data_graph_value_vec` | **yes, generically** | registered as `VecLane`s at `contracts/search_config.py:74-75`, read by the expander rather than by name |
| `lists_vec` | **write-only** | `models/list.py:151` `vec0_upsert`. No read site anywhere |
| `episodes_vec` | **no** | zero reads **and zero writes** in production |
- So: **four vector lanes live, one vector table written and never read, one vector table and one FTS table entirely dead.**
- The thing that looks like an FTS search is not one: the `episodes.gist` filter at `models/transcript.py:521` is a correlated `threads.summary LIKE ?` subquery, `_GIST_MATCH`, not a `MATCH`.

## Three structural facts a Rust migration must reproduce exactly
1. **No triggers.** `grep -c 'CREATE TRIGGER' backend/schema.sql` returns **zero**. The three `content=` tables are external-content FTS5 — SQLite stores only postings plus shadow tables — so every `MATCH` must be joined back to the source by `rowid`, and deletes must be issued as the FTS5 `'delete'` command *with the old column values*. Sync is therefore **application code, not schema**. Laravel's native `full_text` is Postgres/MySQL only, so rule one cannot help here → stays ours.
2. **`indexed_at` is the only sync cursor,** on `episodes` and `data_graph`; the expander's self-heal invariant is `indexed_at IS NULL AND deleted_at IS NULL` — verbatim at `migrations/migration_019_search_indexed_at_backfill.py:37-38`. `migration_009:18` names the failure mode: rows can exist with no FTS postings and no vector lane, and the system notices through that column. A Rust port that writes row and embeddings together without maintaining that flag **silently loses the self-heal**.
3. **`rowid` is a join key no column carries.** `episodes.id` is `TEXT PRIMARY KEY` (`schema.sql:15-16`), so both its companions bind to the *implicit* integer rowid, which is not stable across a copy. `services/versioned_database_service.py:193-195`: "The implicit rowid, named explicitly in every copy: it is the join key between a content table and its vec0/FTS5 sidecars, and no declared column carries it on a TEXT-keyed table." → the safe-keep/restore path in upgrade.md must defend it; a regression test already exists.

## What this changes
- **Spike 0a shrinks:** prove `vec0` for **four live lanes plus one write path**, not six tables and everything behind them. Same risk, smaller spike → spike-0a.md.
- **Decision 20 (answered 5 Dec: Delete):** `episodes_fts` + `episodes_vec` + `lists_vec` are deleted in v2 → the initial migration declares **2 FTS5 tables and 4 vec0 lanes, not 3 and 6**; pass 8 loses the list `vec0_upsert` write path; the expander loses two `VecLane` registrations it never read back; `file_index_fts` and `example_embeddings` untouched. Rationale recorded before the answer: both were *maintained* (a migration rebuilds one, a backfill stamps the other's cursor) and never read, and skills had been deleted ten hours before the baseline → vestigial candidates; but "nobody reads it today" ≠ "nothing will read it", so it needed a decision, not an assumption.
- `lists_vec` got the same question: an embedding generated on every list create and rename, never searched — either it feeds something not yet found, or it pays per-write cost for nothing.
- Count reconciliation with `~/notes/chalie-port/17-memory-brain.md` (51 KB / 379 lines), which says **4 FTS5 / 7 vec0** against this plan's **3 + 1 and 6 + 1**: same objects, different denominators. No contradiction.

## §12.6 Skills are already dead — and one data hazard survives them (restored after the split dropped it)
- Skills were removed **ten hours before the baseline**: **168 files, 5,198 deletions**, incl. `SkillsView.vue` (405) and `api/skills.ts` (75). Brain page, endpoints, after-turn suggestion channel, playbook index — all intentionally gone. **Do not port skills**; v1.3 docs, the installer and older snapshots still describe them, and a `make:skill`-style generator would otherwise look like a natural pass-5 artefact.
- **The live hazard, and the reason this section is not prose:** `migrations/migration_009_system_kind_split.py:42` still discriminates `data_graph` rows with `source NOT LIKE 'skill:memory:store:%'` — a prefix the deleted memory skill wrote. **That predicate must survive into the Rust `data_graph` migration**, because existing databases contain those rows even though the code that wrote them is gone. Drop it and existing rows silently re-classify.
- Vestigial vocabulary survives inside the code we *are* porting and will mislead a Rust port: `_SKILL_TAG_RE` / `_unwrap_skill_tag` (`services/rich_media_parser.py:142-161`) is the *tool-envelope* unwrapper; `abilities/home.py`, `email.py`, `ubiquiti.py` say "innate skill" in docstrings; `list.py:250` and `schedule.py:63` log under `[LIST SKILL]` / `[SCHEDULER SKILL]`. Rename all of it to *ability* / *tool envelope*.

## Ladder effect
- **Ladder effect:** pass 8 gets a **tick and a health signal**, not a thread — ticks are near-free in the framework, so self-heal stops being boot-only. A genuine improvement over the Python rather than a translation, and the first place the queue-and-tick story buys correctness instead of just deleting code. Whether v2 also fixes the freshness gap and the `scheduled_items` hole is decision 24.


## Pointers — what this chunk no longer holds
The sync engine (§12.23): one daemon thread, one scan at boot, the sync predicate, the freshness hole → memory-sync.md.
