# Memory v4 swap — APPLIED 8 Dec (row 43 = B, vectors = A)

Working tree at `40bfc01b`. Not yet compiled: a cancelled lane left a half-finished
pagination refactor (32 errors, none of them memory-related), so every line here is
written, not verified. Verification order is at the bottom.

## Decisions

- **Row 43 = B** (Dylan, 8 Dec 09:52), with his caveat that tip is more nuanced than a
  table swap. It was. Corrected census: **10 objects out, 3 in**, not 3 out 3 in.
- **Vectors = A** (Dylan, 8 Dec 12:24): follow tip fully. One vec0 lane survives,
  `scheduled_items_vec`. `sqlite-vec 0.1.9` + `libsqlite3-sys` stay registered in
  `src/db.rs` for that one table. Rule recorded in the migration: re-adding a vector
  lane needs a reader in the same change.

Reference is `origin/rc-1.4.0` = `27d0878a`, 46 commits past port base `cf9fa264`. Tip
moved twice during this work (`3347927a` → `27d0878a`); re-read before comparing.

## Schema

`database/migrations/2026_12_02_000400_create_memory_tables.rs` — replaced wholesale.
Out: `episodes` (+ 7 indexes), `memory_graph`, `memory_map`. In, copied from tip
`backend/schema.sql`:

- `memories(id AUTOINCREMENT, happened_on NOT NULL, line NOT NULL, body NOT NULL,
  created_at, updated_at)` — both timestamps `DEFAULT (datetime('now'))`
- `memory_keywords(memory_id, keyword)` PK pair, FK `ON DELETE CASCADE`,
  `idx_memory_keywords_keyword`
- `memory_links(from_id, to_id)` PK pair, `from_id` CASCADE, `to_id` RESTRICT (the
  default — omitting `ON DELETE` is deliberate, tip writes it that way),
  `idx_memory_links_to`

No `channel`, `retrieval_weight`, `deleted_at`, `consolidated_into`, `indexed_at`,
embedding, FTS or vec0. Retrieval is `LIKE` + keyword `EXISTS`.

`database/migrations/2026_12_02_000600_create_search_tables.rs` — now two objects:
`scheduled_items_vec` (vec0), `data_graph_fts` (fts5). Dropped: `data_graph_key_vec`,
`data_graph_value_vec` (+ their fts5 and their parent tables), `memory_graph_fts`,
`memory_map_cues_vec`.

**Migration semantics.** These files are edited in place, not superseded by new ones.
The migration repository records `000400` as already applied, so an existing v2 dev DB
keeps the old trio forever. A fresh DB file is required. There is no live v2 DB, so
this is free today; it stops being free the moment one exists.

## Code

| File | Change |
| --- | --- |
| `src/models/memory.rs` | new: `#[model] Memory` for `memories` |
| `src/models/{episodes,memory_graph,memory_map}.rs` | deleted; 2 lines each in `models/mod.rs` |
| `src/routes.rs` | `/memory` group deleted (`:62-64`); `post /threads/edit/{id?}`; `get`+`post /settings/auto-archive/{id?}`. Still 108 routes |
| `src/http/actions/memory.rs`, `src/dto/query/memory.rs`, `src/dto/response/memory.rs` | deleted + 3 `mod.rs` lines |
| `src/http/system.rs` | `records` rewritten onto `memories` |
| `src/dto/contract/observability_records.rs` | `source` field removed — tip's `RecordsPage` has none |
| `src/dto/query/system.rs` | `source` param removed; `offset` is `Option<String>` through `offset_only` |
| `src/dto/request+response/settings.rs` | `AutoArchiveChange { days }`, `AutoArchiveResponse { days }` |
| `src/dto/request+response/threads.rs` | `ThreadQueueEditChange { message }`, `ThreadQueueEdit { turn_id, message }` |
| `src/http/actions/settings.rs` | `auto_archive_get` / `auto_archive_post` |
| `src/http/actions/threads.rs` | `edit` + `QueueRow` |

Stub census: **41 → 40** (`memory::search` gone), and both new routes land with real
bodies rather than 501.

## Handler contracts, with the divergences named

`GET /api/system/observability/records` — tip `api/system.py` records handler +
`MemoryRow.records_page` (`models/memory.py`). `LIKE` on line/body plus keyword
`EXISTS`, all with `ESCAPE '\'` and `%`/`_`/`\` pre-escaped; `ORDER BY happened_on
DESC, id DESC`; cap 250 (`_RECORDS_LIMIT`); `has_more` from fetching `limit + 1`, never
a `COUNT(*)`. Keywords `ORDER BY keyword`; links out and links in both `ORDER BY
m.happened_on DESC, m.id DESC`. Row ids passed to the three follow-up queries as one
JSON string through `json_each(?)` — tip's own trick, copied rather than inventing an
in-list.
**Fixed while here:** my first version passed `limit` to `LIMIT`, so `rows.len()`
could never exceed the cap and `has_more` was permanently `false`. Now fetches
`limit + 1`.

`POST /api/settings/auto-archive` — window `Literal[1,3,5,7,14,30,90]` (`api/request/
settings.py:39`), `null` deletes the row (`thread_archive_service.py:58-64`), response
echoes the input rather than a re-read (`auto_archive.py:45-49`). Row written with
`value_type = 'int'` and v1's description string (`thread_archive_service.py:47`),
because the Brain renders settings descriptions.
**Divergence, deliberate:** an out-of-set window answers `422 "Validation failed"` —
v1's uniform boundary text (`api/dto/boundary.py:44`). v1 also returns a `details`
array of pydantic errors; v2 has no per-field validation body, so that array is
absent. Wire difference, not parity.
**Divergence, minor:** `auto_archive_get` uses `parse::<i64>()`; v1's `int(raw)` also
accepts whitespace, `+` and `_` digit separators. v1 only ever writes this key from
the `Literal`, so the gap is unreachable through the API.

`POST /api/threads/edit/{id}` — v1 `ThreadsEdit` (`api/actions/threads/edit.py`) +
`MessageQueueService.edit_user_message` (`services/message_queue_service.py`). Empty
after trim → `400 "A message can't be empty"`. No waiting row → `409 "That message has
already started, so it can't be edited."`. Row found by
`channel = scope AND role = 'user' AND thread_id = <url id>`.
**v1 naming hazard, preserved:** the URL param is documented and returned as
`turn_id`, but v1 passes it to `MessageQueue.waiting(channel, "user", thread_id)`, so
it is matched against `thread_id`. Response field stays `turn_id` for wire parity.
**Divergence, deliberate:** added `ORDER BY id ASC LIMIT 1`. v1's
`Model.filter(...).first()` (`models/query.py:180`) applies `LIMIT 1` with **no
ORDER BY**, so which row wins is SQLite's choice. Pinning it to the oldest is v1's
usual behaviour made deterministic.
**Not implemented:** v1 then calls `Websocket.broadcast(TurnSignal.queued(...))`
(`edit.py:66`). The crate has no websocket surface (pass 6), so the write lands
without the signal. Commented at the call site.

## Verified vs unverified

Verified by hand, `sqlite3` on a throwaway file:
- the three `CREATE TABLE`s plus both indexes parse and run, exit 0
- with `PRAGMA foreign_keys = ON`, `DELETE FROM memories` cascades both child tables
  (`0/0`); with it off nothing cascades — so the pragma is load-bearing
- laravel-rust sets `pragma foreign_keys = on` for queries
  (`laravel-rust-database-0.2.0/src/db/transaction.rs:1049`) and toggles it OFF around
  a migration (`db/migrations/database.rs:69,85`), which is the correct SQLite
  behaviour

NOT verified: `cargo check`/`clippy`/`fmt` since the swap; `migrate` against a fresh DB
with a table census; `records` on the wire; `auto-archive` round-trip; `threads/edit`
409 path. Sequence after the pagination lane lands: gate green → `make migrate` on a
throwaway `CHALIE_DATABASE` → census `sqlite_master` and expect **2 fts5 + 1 vec0** and
the three `memories*` tables → then the three handlers over curl.

## Still gated on other passes

- `memory_write` / `memory_read` / `memory_search` / `memory_delete` agent abilities,
  `models/memory.py` (471 LOC), the `memory_conversion` service (253 LOC) and the two
  nightly jobs — all on the unported agent runtime. Tip's memory store has **no HTTP
  write path**: `records` is read-only. Nothing in v2 can populate `memories` until the
  runtime lands.
- The auto-archive sweep itself, `cron/jobs/auto_archive.py` — pass 5.
