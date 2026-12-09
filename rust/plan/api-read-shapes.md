# D13 — the API read shapes at v1 tip (adopted 9 Dec 2026)

Dylan's ruling: "I'm currently cleaning up the API parameters and payloads and
alongside it a rework to the front-end on how data is loaded to make it much
faster. Adopt those changes in the rust port."

Reference: `/Users/dylangrech/dev/chalie-v1tip`, read-only, v1 tip
`7c41a42b40f2e063d5bdce937f366824fa09a7e0`. Every line number below was read off
that checkout on 9 Dec 2026; earlier notes in this repo cite pre-tip line
numbers and are corrected here where I touched the file.

## A — `GET /api/threads/{id}` returns a HEAD, not the conversation

v1 `api/endpoints/threads.py:82-83` (`ThreadsEndpoint.get`): reads
`ThreadPage.from_query()`, then
`_serializer().serialize(channel, id, config_type, page.limit, page.before)`.
The response DTO is `api/response/threads.py:26-46` `ThreadBlock`; there is no
`messages` in it. The conversation left the thread read.

`services/turn_serializer_service.py:292-326` `serialize()` names every key and
its fallback, in this order (which is the wire order, because pydantic emits the
class order):

| key | source | fallback |
| --- | --- | --- |
| `thread_id` | the id the caller addressed | — |
| `gist` | `GistService.bulk_get` → `Thread.summaries`, i.e. `threads.summary` | `None` |
| `preview` | `span[0][:200]` (`_PREVIEW_CHARS` = 200, `:39`) | `""` when there is no span |
| `last_activity_at` | `span[2]`, the stored stamp verbatim | `None` |
| `working` | `TurnExecution.open_turn(...) is not None` | `false` |
| `duration_ms` | `_duration_ms(span)` (`:286-288`) | `0` |
| `turns` | `kept` — turn-opener row ids, OLDEST FIRST | `[]` |
| `last_row_id` | `span[3]` | `0` |
| `has_more` | from `turn_starts` | `false` |
| `type` | the scope's `config_type` | `None` when addressed by channel |
| `channel` | `channel` **only when `config_type` is None** | `None` |
| `crashed`, `cancelled` | `_end_state(latest)` (`:134-139`) | `false` |
| `archived` | `Thread.feed_states` | `false` |
| `project_id` | `Thread.feed_states` | `None` |
| `unread` | `Thread.feed_states` | `false` |
| `context_size` | `Thread.feed_states` → `threads.context_size` | `None` |
| `questions` | `AskUser.questions_on(Origin(type, thread_id))` | `[]` when `config_type` is None |

The id query: `models/transcript.py:244-258` `turn_starts(channel, thread_id,
limit, before)` —

```sql
SELECT id FROM transcript WHERE channel = ? AND turn_id = ? AND {_TURN_START}{bound}
UNION SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ?{bound}
ORDER BY id DESC LIMIT ?
```

`_TURN_START` (`:54`) is `(role = 'user' OR tool_call_id IS NOT NULL) AND
joined = 0`; `bound` is `" AND id < ?"` only when `before` is given; `LIMIT` is
`-1` when `limit` is None (SQLite for "all") and `limit + 1` otherwise, so
`has_more = limit is not None and len(ids) > limit` is a fact of the read; the
return is `list(reversed(ids[:limit]))`. The `MIN(id)` branch is not decoration:
a thread whose oldest row is not an opener (a delegate's input row, a joined
row) would otherwise never have its first turn listed.

The paging helper: `api/thread_page.py` `ThreadPage.from_query()` — `limit` and
`before`, both optional, each required to be all-digits and >= 1, else a 400
reading exactly `<name> must be a positive integer`. **There is no server-side
default of 5** and no clamp: `limit=None` means every turn. The "5" in the
upstream commit message is what the web client asks for.

`serialize()` then trims (`:301-304`):

```python
kept  = turns if before is not None else _drop_trailing_cancelled_orphans(turns, latest)
dropped = turns[len(kept)] if len(kept) < len(turns) else None
span  = None if turns and not kept else Transcript.thread_span(channel, turn_id, dropped)
```

* `_drop_trailing_cancelled_orphans` (`:274-284`): while the thread's newest
  execution was `cancelled` and the thread is not a delegate's
  (`TurnExecution.drops_orphans`, `models/turn_execution.py:84-86`), re-read the
  newest candidate turn (`Transcript.turn_rows`) and drop it while
  `cancelled_orphan_cutoff` (`turn_execution.py:88-95`) is 0 — i.e. while every
  one of its rows, after `_relabel_roles` (`:267-272`), is `("user", joined =
  False)`. A cursor read (`before` given) skips the whole rule.
* `thread_span` (`models/transcript.py:278-291`) answers the opener content, the
  first and last `created_at`, and `MAX(id)`, optionally below one row id. The
  OLDEST dropped id is that ceiling, so a cancelled tail does not date the
  thread.
* `_duration_ms` subtracts two `parse_utc` reads. In the port it is
  `strftime('%s', …)` on the same two rows: SQLite reads a naive stamp as UTC
  exactly as `parse_utc` does, so the number is the same — but a stamp SQLite
  cannot read answers 0 here where v1 raises. See "not reproducible".

`GET /api/threads/batch` (`api/actions/threads/batch.py:23-33`) runs the same
`serialize()` per id, with ONE `ThreadPage.from_query()` shared by the whole
batch, and silently skips an `id[]` entry that is not all digits.

## B — new resource `GET /api/turns/{id}`

v1 `api/endpoints/turns.py`, 39 lines: `_FIELD = re.compile(r"[a-z_][a-z0-9_]*")`
(`:14`), `_fields()` (`:17-22`) splitting `?fields=` on `,`, dropping empty
entries, and rejecting any entry that does not `fullmatch` with an `EndpointError`
(status 400, `exceptions/exception.py:15-18`) reading exactly

```
fields must be parameter names: <bad, entries, joined>
```

`get` (`:35-39`) calls `turn_serializer_service.turn(turn_id, fields)`
(`:329-335`) and answers `Turn` (`api/response/threads.py:55-60`: `turn_id`,
`thread_id`, `messages`), or `NotFoundError("Not found")` — 404 — when that
serializer answers `None`. v1's route has `id_type = int`, so a non-integer id is
a 404 before the handler runs.

`turn(turn_id, fields)`: `Transcript.turn_rows(turn_id)` (`models/transcript.py:
260-276`) reads the row whose **id** is the argument, takes that row's channel and
thread, finds the next turn-opener above it (`_TURN_START` again) and returns the
rows in `[id, next)` ordered `id ASC`. `[]` — hence 404 — for an unknown id or a
row with no thread. `thread_id` is `rows[0]["turn_id"]`. v1 does NOT check that
the row opens a turn: a row in the middle of a turn answers that row up to the
next opener.

## C — a turn read's tool calls carry only the action and the fields it names

`git -C /Users/dylangrech/dev/chalie-v1tip show 7c41a42b --
backend/api/response/tool_calls.py backend/models/tool_call.py`:

* `models/tool_call.py:87-97` `chips(transcript_ids, fields)` is new:
  `SELECT id, transcript_id, tool_name, COALESCE(summary, '') AS summary, state,
  created_at, ended_at, json_patch('{}', json_object(<for each field:
  ?, json_extract(params, ?)>)) AS params FROM tool_calls WHERE transcript_id IN
  (…) ORDER BY id`. `result` is **not selected**. Each field is bound twice — the
  `json_object` key and the `$.\"field\"` path — so the selection is done by
  SQLite.
* `_tool_call_chips` (`turn_serializer_service.py:116-132`) builds the chip from
  exactly those keys — `id`, `tool_name`, `params`, `summary`, `state`,
  `ended_at`, `delegate` — and hides `COMPACTIONS`
  (`services/turn_compaction_service.py:12` = `thread_compaction`,
  `turn_compaction`).
* `api/response/tool_calls.py:16-29` `ToolCallDetail` gains
  `card: object | None = None`, filled by the per-call read
  (`turn_serializer_service.py:359` → `services/rich_media_parser.py:51`), so a
  card in a reply is a reference to that row and opening the row is the only
  read that carries the card and the result.
* `api/dto/chip.py:5-12` `DelegateRef` carries `thread_id`, and `api/dto/message.py`
  `Message` carries no `turn_id` at all (v1 `262279a8` freed the name).

## Rust files touched (measured with `wc -l` after the change)

| file | lines | what changed |
| --- | --- | --- |
| `rust/src/dto/contract/chip.rs` | 26 | `DelegateRef.turn_id` → `thread_id`; `Chip` keys = v1's seven |
| `rust/src/dto/contract/message.rs` | 47 | `Message.turn_id` removed (v1 tip's `Message` has no such key) |
| `rust/src/dto/query/mod.rs` | 172 | module doc: thread reads page by turn window through `positive` |
| `rust/src/dto/query/threads.rs` | 179 | `ThreadPage` (`limit`/`before`, all-digits and >= 1 else the exact 400), `Paged::page()`, `TurnFieldsQuery` with `_FIELD` and the exact 400, batch query takes the shared page |
| `rust/src/dto/response/threads.rs` | 163 | `ThreadBlock` = v1's 18 keys in v1's order; `ThreadSummary.turn_id` → `thread_id` + `context_size`; new `Turn` |
| `rust/src/dto/response/tool_calls.rs` | 32 | `ToolCallDetail.card` |
| `rust/src/models/transcript.rs` | 256 | `TranscriptRead` trait: `turn_starts`, `span`, `turn_rows` — v1's SQL verbatim |
| `rust/src/models/tool_calls.rs` | 214 | `ToolCallRead::chips` (fields chosen in SQL), `detail`, `by_turn`; the `$pad` sentinel so an empty whitelist still answers `{}` |
| `rust/src/http/turns.rs` | 733 | `block()` = `serialize()`; `body()` = `turn()`; `shed_orphans`/`drops_orphans`/`cutoff`/`orphan`/`relabel`; `project()` takes the field whitelist; chips filtered by `agent::mesh::COMPACTIONS` |
| `rust/src/http/actions/threads.rs` | 528 | batch reads one shared `ThreadPage` and hands it to every block |
| `rust/src/http/endpoints/mod.rs` | 14 | `pub mod turns;` |
| `rust/src/http/endpoints/threads.rs` | 94 | `show` reads `scope.page()`, answers `Json<ThreadBlock>` |
| `rust/src/http/endpoints/tool_calls.rs` | 214 | `show` now reads through `ToolCall::detail` (the duplicate in-handler CTE is gone), `pages()` through `ToolCall::by_turn`; `card: None`; `DelegateRef.thread_id` |
| `rust/src/http/endpoints/turns.rs` | 48 | NEW — `GET /api/turns/{id}` |
| `rust/src/routes.rs` | 204 | `/turns` group, `GET /{id}` |

## Not reproducible, and why

1. `context_size` — **not reproducible because this crate's `threads` table has
   no `context_size` column.** v1 reads it in `Thread.feed_states`
   (`models/thread.py:183`) and writes it from the turn loop
   (`Thread.set_context_size`, `models/thread.py:129`). The v2 turn loop already
   states the same residue (`src/agent/mesh.rs:532-535`: "v2's
   `models::thread::Thread` has no such column yet (the models lane owns that
   file)"), and `src/models/thread.rs` is not mine to change; a migration would
   land on the D11 write-path lane. The key is on the wire as `null`, never
   guessed.
2. `questions` — **not reproducible because there is no ask store in v2**
   (`src/http/actions/asks.rs` answers 501). v1 answers `[]` only when the block
   is addressed by channel; for a typed lane it queries `AskUser.questions_on`.
   Here it is always `[]`, which is v1's channel-addressed value.
3. `card` — **not reproducible because `services/rich_media_parser.py` (the
   skill-tag parser behind `card()`, 125 lines) is not ported.** The key is on
   the wire as `null`.
4. `_duration_ms` on an unparseable stamp — **not reproducible exactly: v1
   raises (`parse_utc`) and the request 500s; `strftime('%s')` answers NULL and
   the port answers duration 0.** v1 has no fallback here, so a 0 can only come
   from a stamp that is not `%Y-%m-%d %H:%M:%S`.
5. `chips()` scoping — v1 selects `WHERE transcript_id IN (the ids being
   rendered)`; `db::query!` binds values and cannot splice an id list, so the
   port scopes by `JOIN transcript … WHERE channel = ? AND turn_id = ?`. The row
   set is identical for a turn read; a row whose own turn number differs from its
   channel's turn window cannot happen, since these are that turn's rows.
6. `json_object()` with no fields — v1 emits `json_patch('{}', json_object())`;
   `db::query!` refuses an empty splice list, so one sentinel pair
   `$pad`/`""` is always projected and removed again **in SQL** by
   `json_remove(…, '$."$pad"')`. `$pad` cannot collide with a whitelist entry:
   `_FIELD` is `[a-z_][a-z0-9_]*`. The wire answer for `?fields=` empty is `{}`.
7. `transcript.stamp` (a message's `timestamp`) is formatted in SQL with
   `localtime`, which is the server's zone. v1's `for_ui=True`
   (`turn_serializer_service.py:96`) renders in the person's telemetry timezone
   (`locale_service.py:159-163`), which this crate has no primitive for. SQLite
   also has no `%b`, so the month name is mapped from `%m`.
8. v1's `?fields=` reads `request.args.get("fields", "")` — the FIRST `fields`
   parameter only; a repeated `fields=` is not merged. The port matches
   (`TurnFieldsQuery.fields: Option<String>`).

## The wire JSON observed

(proved by running, not by test — see below)
