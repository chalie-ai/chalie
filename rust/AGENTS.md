# Chalie v2 — Laravel for Rust

Chalie 2.0.0: a port of the Python assistant in `../backend/` onto Laravel for Rust.
`../backend/` is frozen reference material — read it, never edit it. Everything you write
goes under `rust/`. Plan and decisions live in `plan/` (load `plan/INDEX.md` first).

## Project Layout

- `src/app.rs` — `Application::configure()`: migrations, seeders, auth, routing, middleware.
- `src/config/` — config sections. `src/config/database.rs` is the one place the database is named.
- `src/models/`, `src/http/handlers/`, `src/http/middleware/`, `src/console/` — as the framework expects.
- `src/testing.rs` — `create()` / `configure()` for `#[laravel::test]`.
- `database/migrations/`, `database/seeders/` — Rust files compiled in via `build.rs`.
- `tests/` — `#[laravel::test]` feature and unit tests.
- **No `resources/js/`.** The Vue SPA in `../frontend/` stays (decision 10). The
  `inertia-frontend` skill does not apply to this application.

## Commands

```sh
export PATH="$HOME/.cargo/bin:$PATH"   # cargo is NOT on a non-login shell's PATH; make and
                                       # docs-path.sh both fail without this
make check                             # fmt --check + clippy -D warnings + test
cargo test                             # or: cargo test <name>
touch src/app.rs && cargo test         # force the test DB copies to rebuild
cargo run -- migrate                   # the `laravel` CLI is not installed here
```

Toolchain is pinned in `rust-toolchain.toml` (1.99). The crates require `rust-version = 1.99`;
do not work around it with `--ignore-rust-version`.

## Framework Docs — read before using any framework API

The `laravel-rust` crate bundles the Markdown docs for the exact pinned version. Locate them:

```sh
sh .agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh
# → ~/.cargo/registry/src/…/laravel-rust-0.2.0/docs   (69 guides, 1.8 MB)
```

Start at `<docs>/documentation.md` for the table of contents. Never guess an API from Laravel
PHP or from another Rust framework. The crate root also carries `UPGRADE.md` (per-minor-version
API changes — 0.2 may break, Cargo pins it).

## Decisions That Change What You Write

Citations are `path:line` against the Python base commit `cf9fa264`; details in `plan/`.

- **SQLite only.** `laravel-rust = "=0.2.0"` with `database-sqlite`; never enable `database-postgres`.
- **One database file, no version in the name**: `storage/app/chalie.sqlite` (decision 18, option D).
  `DATABASE_URL` wins over `CHALIE_DATABASE` because `apply_env` runs last — that is how tests
  and the sidecar point elsewhere.
- **Migrations are forward-only.** The framework has no `down` and no rollback command. Never edit
  or rename a migration that has shipped; write a new one. Accept `&mut AnyTransaction` by default;
  take `&AnyConnection` only for a statement that cannot run in a transaction.
- **Do not use the framework's search or vector layer on SQLite.** It refuses at compile/run time:
  `full-text search runs only on PostgreSQL and MySQL, not SQLite`
  (`laravel-rust-database-0.2.0/src/db/builder/compile.rs:1069`) and
  `full-text indexes run on PostgreSQL, MySQL, and MariaDB, not SQLite`
  (`…/src/db/schema/compile.rs:569`). Note `docs/search.md:92` claims SQLite full-text works —
  the code says otherwise. Search and vectors are a Chalie-owned repository over FTS5 + `vec0`.
- **`vec0` is statically linked**, not loaded: `sqlite-vec = "=0.1.9"`, registered with
  `sqlite3_auto_extension`. There is no `load_extension` path (SQL `load_extension()` returns
  `not authorized`). Do not upgrade the pin until the `0.1.10-alpha.4` tarball is verified.
- **Do not create** `episodes_fts`, `episodes_vec` or `lists_vec` (decision 20 — deleted).
- **Use the framework's table macros** for its own tables: `laravel::session::table!()`,
  `cache::tables!()`, `queue::tables!()`, `feature::table!()`, `workflow::tables!()`.
- **Single user** (decision 19). No password-reset, email-verification or per-principal columns.
  `vault_config` keeps `CHECK (id = 1)`.
- **Seeders must be idempotent and able to re-tighten**: `INSERT … ON CONFLICT (…) DO UPDATE SET
  setting = excluded.setting`. v1's `apply_seed()` was insert-or-ignore and could never re-tighten
  a drifted row (`backend/services/policy_manager.py:203-226`) — do not reproduce that.
- **Config is the read path** for `deployment_domain` / `ssl_enabled`; the Brain dashboard keeps
  the write path via a persisted override layer (decision 17). No backup/restore product in v2
  (decision 26); the only safety net is the pre-DDL file copy (decision 18) — `VACUUM INTO` cannot
  run inside a migration, so it belongs to the migrator's caller.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — locating version-matched docs, structure, resource handlers, style.
- `database-and-models` — models, typed queries, relationships, forward-only migrations, factories.
- `validation-and-input` — `Valid<T>`, `Query<T>`, authorization hooks, custom rules.
- `auth-and-authorization` — authentication, `#[policy]` structs, permission checks.
- `queues-and-workflows` — jobs, durable workflows, events, listeners, scheduled tasks.
- `testing-laravel-rust-apps` — feature tests, `refresh_database()`, factories, seeding, fakes.
- `inertia-frontend` — **not applicable to Chalie**; kept only for reference.
