# Upgrade & Database-File Model — decision 18, option D
LOAD-WHEN: you touch migrations, the release/install/upgrade path, the safe-keep, snapshot restore, or any `.sqlite` filename
RELATED: decisions.md #18 #26 #27, database.md, spike-0a.md, python-surface.md
SOURCE: §12.15 (909-938), §12.27 (1215-1247), §16.2 (1435-1438)

## LOCKED model — option D (Dylan, 4 Dec 08:15 CET), none of A/B/C
| schema truth | upgrade | rollback | retention |
|---|---|---|---|
| ordered Laravel migrations, **one live file** | `migrate` in place, forward-only | **manual file restore, no tooling** | **1** safe-keep |
- Spec close to verbatim: transition to the Laravel migration model; **completely drop** the fresh-db + data-copy model. On a release/update **always take a full copy of the database and keep it as a safe-keep** so a revert to an earlier version is possible. **No retrieval tooling** — the file is simply there, and whoever runs Chalie can fetch it by hand and bring Chalie back to a previous version. **Exactly one backup at a time**: three updates means the first backup was overwritten by the second, while the third version is the live one.
- **Why the safe-keep is load-bearing, not decoration** (measured, not the originally assumed reason): when a migration fails, every migration before it **stays applied and recorded**, the one live file is left at a partially-built schema, and nothing undoes them; and a migration written with `&AnyConnection` does not roll back even its own writes (`fail_tx` left 0 rows, `fail_nontx` left 1) → spike-0a.md §15.2. That is precisely the failure the copy-forward's corrupt-table isolation defended, and why the in-place converge shipped in 1.3.0 and *was reverted*. The pre-DDL copy replaces that protection and must be taken **before** any DDL, not after.
- **Free property:** Laravel's migration ledger lives in the database file itself, so a restored safe-keep carries its own migration state — no separate bookkeeping can disagree with the schema beside it. §15.2 confirms live: the failing migration was the only one absent from `migrations`.
- Spike 0a became mandatory by this decision and its wording sharpened: `vec0` loads; the virtual table is created inside a migration; one KNN query; survival across an alter-table against a trigger; a pre-DDL copy tested against a database carrying fts5 and `vec0` shadow tables. Under option D the **ATTACH-a-second-file half of the spike falls away** — there is no second live file → spike-0a.md.

## What dies
- `versioned_database_service.py` (**728 lines**) — the whole table-by-table copy-forward, the corrupt-table isolation, the `.incomplete-<timestamp>` aside, the retention-3 prune.
- `schema.sql` as schema source of truth; `backend/migrations/runner.py` with its 26 ledger steps and `_LEGACY_STEMS`; the `database_lineage` table.
- The per-release filename itself — `FileMapperService` builds `data/chalie-<version>.sqlite` at `:25, :54, :71` and recognises release files at `:80`; all of it goes.
- The virtual-table carry rules (vec0 rows copy, fts5 rebuilt) and the `sqlite_sequence` carry, because there is no second file to carry between.

## What survives, shrunk to one job — the safe-keep
- Use SQLite's **online backup API**, not `cp`. Prior art is already inside Chalie: `services/snapshot_service.py:186-190` opens both ends and calls `src_conn.backup(dst_conn)`, its own comment reading *"file via the backup API — yields a clone with no sidecar files"*.
- A plain copy is not merely torn, it is **silently stale** — `integrity_check` still says `ok` → spike-0a.md §15.5. `VACUUM INTO` is the recommended statement, but it **cannot run inside a migration** under either signature → spike-0a.md §15.7. So the safe-keep is a separate connection opened by the migrator's caller **before it dispatches**.
- Measured sizes, live at 08:05 CET:
| file | bytes | MB |
|---|---|---|
| `chalie-1.4.1.sqlite` (live) | 743,301,120 | 743.3 |
| `file_index.sqlite` | 5,887,430,656 | 5,887.4 |
| `mcp_tools.sqlite` | 212,992 | 0.2 |
| three release DBs on disk today | 2,066,518,016 | **2,066.5** |
- Main-only safe-keep: live + 1 = **1,486.6 MB** — a 580 MB saving against today. Volume: 471,482 MB total, 361,380 used, **72,089 MB available**.
- Retention, sharpened rather than reversed (§15.7): because the safe-keep cannot run inside the migration it necessarily predates that migration's DDL, so **one** safe-keep is sufficient to recover from "this migration broke it" — Dylan's stated model, and it holds. It is **not** sufficient for "we only noticed release N+3 had mangled the data", where the pre-DDL copy of migration N is already gone. That is the case for 2 rather than 1, and the only argument for reopening the number.

## Decision 27 — what the safe-keep covers (OPEN)
- Only the main database is versioned today: `versioned_database_service.py` never mentions `file_index` or `mcp_tools`, so those two are shared across releases and never copied.
- Main-DB-only: a manual restore leaves `file_index.sqlite` at the newer schema against an older main DB. All three: **6,630.9 MB live + the same again as a safe-keep = 13,261.9 MB**, roughly 18% of the free space on the mini.

## Decision 26 — answered 5 Dec, one ambiguity left
- Answer: "I changed my mind, we dont create the backup, users deal with that" → no backup or restore product in v2, no pinned per-release binary artifact, no restore tooling; a revert is the operator's problem.
- One safe-keep is a one-release window and is only a rollback if the **older binary** still exists: restore the file, install the previous build. Today's install is `curl | bash` against latest with no pinned per-release artifact.
- Related and **unverified**: vault key material is **not in the database** — `services/vault_service.py:13` says the key-material backup lives under `data/secure/`, with its own retention of 6 (`_BACKUP_RETENTION = 6` at `:36`, pruned at `:473`), and `:295` has an explicit `UNRECOVERABLE — the vault key is corrupted` path. A DB-only safe-keep does not carry key material. Whether an old database plus whatever key backups survived is always a valid pairing is **not verified here**, and must be before anyone trusts a hand revert.
- **Still his to resolve:** whether "users deal with that" also kills decision 18's **automatic pre-DDL file copy**, which is a different object — internal safety, not a feature. Spike 0a measured why it matters: a failing migration left earlier migrations **applied and recorded**, `fail_nontx` left 1 row committed where `fail_tx` left 0, and nothing undoes the applied set. An in-place migration on one live file with no copy can leave a permanently half-built schema with no Chalie-owned way back. **Working default until he says otherwise: the pre-DDL copy stays**, and 27 stays open alongside it. If 26 kills the copy too, 27 becomes moot.

## What the deleted model actually was (§12.15 — why option D was chosen knowing the cost)
From `versioned_database_service.py`'s docstring and code, read in full 3 Dec:
- One `.sqlite` file per release, `data/chalie-<version>.sqlite`; on the first boot of a new build the file is built from `schema.sql`, then the previous release's rows are copied forward **table by table**. Verbatim: *"An existing file is never touched again: no ALTER, no DROP, no in-place DDL of any kind."*
- The copy is deliberately **not one transaction**: each table is a single autocommit INSERT-SELECT, so a table SQLite cannot read costs only itself — logged and named in the `database_lineage` row. Converging the live file in place inside one `BEGIN IMMEDIATE` **shipped in 1.3.0 and was reverted** because it "turned one damaged table into a poisoned transaction and a boot that could not complete."
- Virtual tables carried by module: `vec0` rows copy directly, `fts5` indexes are **rebuilt** from their content table (every FTS5 table in the schema is external-content), shadow tables excluded because "writing to one behind its module's back corrupts the index it belongs to"; `sqlite_sequence` carried so ids continue.
- Retention **3 files = a two-release downgrade window**. The file just provisioned is never pruned, because "a downgrade would otherwise delete the database it is about to open." A target file with no lineage row is renamed `<name>.incomplete-<timestamp>` rather than deleted, deliberately not ending in `.sqlite` so the source scan cannot mistake it for a release database.
- Two carries are **stop-on-failure, not skip**: `compactions` rebuilt onto transcript row ids, and thread rows synthesised for pre-thread sources — *"those rows are the conversation's checkpoints, and losing them silently would change what the person's conversation shows."*
- Fixed boot order: snapshot restore, then `provision()` **before the first `Database.conn()`** — nothing may open the main database ahead of it. WAL sidecars are removed with their file.
- **Why this changed pass 1A at all:** Chalie already performs **no DDL at upgrade**, so there is no ALTER-at-boot story to delete, and Laravel migrations run from an empty file produce exactly what `schema.sql` produces today — the models were far more compatible than §6.5 assumed, which asserted the model "goes away" and understated it by an order of magnitude.
- Options rejected on the way: **A** Laravel's model, one long-lived file, hand-written rollback — one fewer concept and no table-intersection semantics ("no column in common with the source, skipped" is a real code path), but it costs the corrupt-table isolation learned in 1.3.0 and two releases of working downgrade. **C** status quo, `schema.sql` snapshot + copy-forward — nothing in v2. **B** hybrid (migrations own the shape, a slimmed service carries rows between per-release files) was the recommendation and is now dead with D.

## Two traps either way
- **Do not port the 26 ledger steps.** They are one-off backfills against shapes already baked into `schema.sql`, so against a fresh Laravel database they are no-ops at best and destructive at worst: `migration_007_scheduler_cron` **deletes every `scheduled_items` row unconditionally**, and `migration_008` re-fires on a v1→v2 ledger-key bump with a legacy sentinel gate. The initial migration is `schema.sql`'s shape, full stop; the ledger history is Python's.
- **`runner.py` is a compat layer for a scheme v2 will not have.** It refuses to run anything when the ledger table is missing ("provisioning has not run … skipping all startup migrations"), and `_LEGACY_STEMS` exists purely so a bumped ledger key still honours an older boot wrapper's sentinel. Delete the whole thing; do not translate it.
