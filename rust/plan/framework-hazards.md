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
