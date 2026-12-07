SOURCE: framework-fit.md §9 (monolith §9 489-503) — moved verbatim out of framework-fit.md on 5 Dec, which now carries a pointer here.
LOAD-WITH: framework-fit.md, gap-register.md, spike-0a.md, database.md
## §9 Known hazards carried forward
- Crate is **laravel-rust v0.1**; features behind optional Cargo flags; no page calls itself beta, but 0.x plus "Inertia client 3.11 or later" is the maturity signal.
- **The most serious find of that pass — sqlite-vec on SQLx is undocumented.** The framework's database layer is built on **SQLx** (`database.md` line 38). Across the full 65-page corpus: **no mention of `load_extension`, of `sqlite-vec`, or of `CREATE VIRTUAL TABLE`**. The SQLite connection URL exposes only `mode`, `journal_mode`, `synchronous`, `busy_timeout`.
- Chalie's `migrations/connection.py` is explicit this is not optional: a bare SQLite connection fails with `"no such module: vec0"` on any `ALTER TABLE … DROP COLUMN` that re-parses triggers, and on any statement touching a `*_vec` table — so the extension must be loaded **for schema DDL, not just for vector queries**.
- Under option B the `vec0` half of §4 rests on an undocumented capability. Three possible shapes, **none verified at the time**: raw SQLx connection via `acquire` loading the extension there; vec tables over a separate non-Laravel pool; or shelling out via `laravel::process` (non-starter for KNN inside transactions). Spike required before pass 8 is trusted; a live reason to reopen §4. **Now answered → spike-0a.md.**
- Packaging tail: `vec0` is a C extension, so a `.dylib`/`.so` per platform must ship and be loadable at runtime — new for a product that today pip-installs `sqlite-vec`.
- Migrations embedded at compile time; `build.rs` watch or silent skips. A missing `mod` line in `src/lib.rs` silently skips the file **and every attribute in it**, no warning.
- `task::background` is not a queue substitute — no retries, lost on an unclean exit.
- Cache-store choice is load-bearing: scheduler overlap locks, `on_one_runner`, debounce, `queue:restart`/`pause` all need a shared store; the default memory store cannot coordinate across separate `schedule:run` processes.
- Redis queue: use a Redis database separate from the cache; no key prefixing, so separate apps need separate servers.
- Jobs: options are compile-time attributes that retroactively govern jobs already queued after a deploy. Renaming a job or workflow struct orphans in-flight work unless `name = "…"` is pinned. Missing model rows silently **delete** the job unless `fail_when_missing_models`.
- Workflows: never the memory store in production; pin `name`; steps must be idempotent; a wait token is not a secret.
- Broadcasting: registering a channel is not authentication — a callback returning `true` lets guests subscribe; extracting `Authenticated<User>` 403s guests automatically.
- Views: template route names are handler module paths rustc cannot check — docs carry an explicit warning to cover views with HTTP tests.

## Model-layer gaps, hit for real by pass 2 tranche 3 (7 Dec, `cargo clippy --all-targets -D warnings` was RED with 26 errors before the fix)
- **`#[derive(Enum)]` emits no `as_str()`.** `laravel-rust-model-macros-0.2.0/src/binding.rs:86-131` generates only `Decode`, `Project` and a Text binding — there is **no accessor for a variant's stored spelling**, which caused 8 of the 26 errors. Four models (`agents.status`, `plan_tasks.status`, `tool_calls.state`, `turn_executions.state`) now depend on it for any string comparison. Workaround that is better anyway: read the TEXT column back as the enum type (`scalar::<AgentStatus>()`), which exercises the framework's own write codec. Worth raising upstream.
- **`db::Json` cannot decode `''`** — pinned as a query *error*, not `None`. Every JSON column whose DDL default is `''` must therefore stay `String` (that is why `memory_map.cues` is not JSON: v1 writes `", ".join(...)`).
- **Composite / `COLLATE NOCASE` UNIQUE constraints cannot be named from `#[model]`** (`data_graph_edges`, `plan_tasks`, `projects`). They ride the DDL; the model sees no unique scope, so a duplicate-key error arrives as a raw constraint failure.
- **`create!` has no insert-select.** `user_synthesis.version` is `NOT NULL` with no default and v1 computes it inside `INSERT … SELECT MAX(version)+1` (`user_synthesis.py:50-53`) — v2 loses that atomicity unless the insert stays raw SQL.
- **No `INSERT OR IGNORE` equivalent.** `emails_sent`'s idempotence in v1 is `INSERT OR IGNORE` on UNIQUE `key` (`email_sent.py:43`); in v2 it becomes a catchable constraint violation or a check-then-insert race.
- **`db::query!` interpolation needs an in-scope name or field path** — a bare `{id}` that was never bound is a compile error (8 of the 26).
- **Key sources, once measured:** every integer key in tranche 3 is `KeySource::Database`; the only `#[key]` in it is `agents.agent_id`. `episodes.id`, `lists.id`, `list_items.id` are String keys.
## Filed as issues — `dylangrech92/chalie-issues`, all tagged `v2.0.0` (7 Dec 00:20)
These are the markers any future Rust test must hang off (decision 34 amended):
- **#16** (`priority: low`) — no `as_str()` on `#[derive(Enum)]`, `binding.rs:86-131`, 4 models affected.
- **#17** (`priority: medium`) — `db::Json` cannot decode `''`; 5 of 9 candidate JSON fields stayed `String` because of it.
- **#18** (`priority: medium`) — no `create!` insert-select (`user_synthesis.version` atomicity), no `INSERT OR IGNORE` (`emails_sent` idempotence), composite/collated UNIQUE unnameable from `#[model]`.
- **#19** (`priority: low`) — `refresh_database()` dies on a file-backed DB carrying fts5/vec0 shadow objects, so test isolation and shipped storage diverge.

## `update!` silently skips the write when the field was already assigned (hit for real, pass 3, 7 Dec)
`update!` is **diff-based, not setter-based**. `laravel-rust-0.2.0/docs/models.md` §Updating models: *"writes only the columns that changed … If no field values actually changed, Laravel **skips the query, hooks, and events completely**."* Source: `laravel-rust-database-0.2.0/src/model/update.rs:479-482` — `let changes = Changes::between(before, model.clone()); if changes.is_empty() { return Ok(None); }`.
- `before` is snapshotted when `model.update()` is called, i.e. **after** any plain assignment. So `m.field = v;` then `update!(m { field })` compares `v` to `v` → empty → **no SQL runs at all**, and the call still returns `Ok(())`. No error, no warning, no affected-row count to notice.
- The macro's shorthand binds the **local variable**, not the field: `laravel-rust-model-macros-0.2.0/src/write.rs:131` maps `Value::Shorthand` to `quote!(#ident)`, so `update!(seen { last_seen_at })` expands to `{ let __laravel_0 = last_seen_at; seen.update().last_seen_at(__laravel_0) }`.
- **Rule for the whole port:** never assign a model field before `update!` on that same field — hand the value to the macro and let it write the row and refresh the in-memory model. Symptom to recognise: a side effect that "passes the gate" but leaves the row untouched while reporting success.
- Second-order gotcha found while fixing it: deleting the assignment can remove the **only type anchor** for `Some(laravel::now().into())` → `E0283: type annotations needed for Option<_>`, because `ZonedDateTime` implements `Into` to more than one target. Annotate it: `let last_seen_at: Option<Timestamp> = …`.
- Not filed as an issue: this is documented framework behaviour, not a framework defect. The defect was ours.

## Tooling note (not filed — our own error)
- **`rustfmt --edition 2021` is the wrong command in this crate** — `Cargo.toml:20` is `edition = "2024"`, and under 2021 rustfmt reorders `use laravel::Enum;` against the approved idiom in `src/models/policy.rs`. Use `cargo fmt`, which reads the manifest.
