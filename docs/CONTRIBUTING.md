# Contributing to Chalie

[MANIFESTO.md](MANIFESTO.md) is the only mandatory read — it carries the vision and the twelve principles every change is reviewed against. This file is the mechanics.

## Repository layout

- `backend/` — Python backend (Flask + SQLite). Entry point: `backend/run.py`. Key packages: `services/` (business logic), `abilities/` (built-in tools), `capabilities/` (external-system adapters), `api/` (REST + WebSocket), `models/`, `workers/`, `migrations/` + `schema.sql`.
- `frontend/` — pnpm workspace (Vue 3 + TypeScript + Vite): `apps/interface` (the user-facing UI), `apps/brain` (the admin/cognitive dashboard), shared code under `packages/`.
- `desktop/` — the macOS desktop app (Tauri 2 + Vue 3): a first-run wizard and the Rust that signs in and points its window at a Chalie server, which serves the same `frontend/` bundles a browser gets. Build steps in [desktop/README.md](../desktop/README.md). Left out of the source archive the installer extracts.

## Setup & running

```bash
python3 -m venv .venv && source .venv/bin/activate
pip install -c backend/requirements.lock -e 'backend[dev]'   # all runtime deps, voice (TTS/STT/VAD) included, plus pytest and mypy
python backend/run.py                   # SQLite auto-initializes; no external services required
```

The `dev` extra holds the test tooling (pytest, mypy); the installer and Docker image install the runtime set only.

The database is versioned per release (`data/chalie-<version>.sqlite`) and is never rewritten in place — a change to `schema.sql` only takes effect in a fresh file. After editing the schema locally, delete the versioned database file (and its `-wal`/`-shm` sidecars) under `data/`, or bump `VERSION`, then restart. Treat a dev container the same way: it's disposable, never built on top of across a schema change.

There is no `.env` and no environment-variable configuration: code-level config is Python constants, runtime settings live in the Brain interface, and secrets auto-generate on first run.

This manual flow syncs Python dependencies only. The headless browser and the on-device voice models are fetched by `installer/install.sh` (or the Docker build) into its install's `resources/`, not by `pip install -e backend/` or `python backend/run.py`. A checkout reads the git-ignored `resources/` at the repo root instead, so abilities that need them fail loudly until you copy them in from an install — on Linux the installer also adds the browser's system libraries:

```bash
cp -R ~/.chalie/app/resources .         # from the repo root, after running the installer once
```

`run.py` will not start with a dependency missing. Before any heavy import it checks every entry in `backend/pyproject.toml` against the installed distributions; if one is absent it names it on stderr, serves a terminal error page on the public port instead of the starting page, and exits non-zero. A backend that boots without its dependencies silently takes the degraded branch of some `except ImportError` and lies about its own state. So after a pull that changes `pyproject.toml`, re-run `pip install -c backend/requirements.lock -e 'backend[dev]'`. The lock itself is regenerated with `uv pip compile backend/pyproject.toml --universal --all-extras --no-header --no-annotate -o backend/requirements.lock`.

Frontend:

```bash
pnpm install
pnpm dev:interface    # or dev:brain
pnpm build            # builds all apps; `pnpm typecheck` and `pnpm lint` before pushing
```

Frontend changes ship with the rebuilt `dist/` committed.

### Local settings

A throwaway test instance can switch off work it does not need, to use less memory, make fewer model calls and never wait for a permission, through an optional `data/settings.json` at the install root (`data/settings.json` in a source checkout, `~/.chalie/app/data/settings.json` on an installed instance). `data/` is git-ignored and an update never replaces it, so the file survives updates. It is read once at start, so a change needs a restart. Every key is a boolean that defaults to `true`; a missing file or key keeps the default, and a file that is not valid JSON, is not an object, or holds an unknown key or a non-boolean value stops start-up with an error naming the file and the problem. Leave a key on whenever the thing you are testing depends on it.

| Key | What `false` switches off | Default |
|---|---|---|
| `voice_synthesis` | Spoken versions of replies, after a reply or from the speaker button, which for a reply with no audio yet reports "Speech could not be generated for this message"; the speech model is never loaded and `text_to_speech` answers that the voice engine could not be loaded. Dictation is unaffected. | `true` |
| `memory_hygiene` | The nightly memory hygiene run and the user synthesis rebuild that ends it. | `true` |
| `permissions` | Every permission check, on every channel: each tool action runs at once, with no request on screen, no permission refusal and nothing added to the blocked log. The stored Allow / Ask / Deny settings are not changed and apply again once the switch is removed. The `question` tool still asks. | `true` |

```json
{"voice_synthesis": false, "memory_hygiene": false, "permissions": false}
```

## Tests

Three markers, three jobs (`backend/pytest.ini`): `unit` (deterministic, no external dependencies), `integration` (needs local services), `e2e` (live network).

```bash
cd backend && pytest -m unit -q    # must pass before any merge — no exceptions
```

Tests exist only to reproduce a reported bug (MANIFESTO P11). A fix ships with exactly one test that replays the reported steps through the real entry point, with little or no mocking, narrow to the broken thing. It carries one comment, directly above it or as its first line: `Bug reported on <YYYY-MM-DD>: <one-line summary of the bug>`. Where the bug is a third party's behavior (a model choosing the wrong tool, a provider's reply), write no test and no mocked stand-in — raise it with the owner. Checks you write to verify your own work are temporary: delete them before you commit. A test that breaks without behavior changing asserts implementation — delete it.

## Code conventions

- All datetimes are timezone-aware UTC via `services.time_utils` (`utc_now()` / `parse_utc()`) — never `datetime.now()`, `utcnow()`, or `fromisoformat()`.
- Both themes, always: frontend styling uses the shared theme's CSS variables, never hardcoded single-theme colors.
- Repo paths resolve through `FileMapperService` — no `Path(__file__)` outside it; runtime `os.path.join(root, …)` is fine, and `sys.path.insert` bootstraps are exempt.
- Schema changes ship with a migration in `backend/migrations/` in the same commit. A migration module exposes `needed(conn)` (self-contained precondition — False on databases already in target shape) and `apply(db_path)`, and registers in `migrations/runner.py`'s `_STEPS`; the runner records each outcome once in the `schema_migrations` ledger at boot.
- No single-use variables — inline `call_func(y)`, not `x = y; call_func(x)`.
- No code comments or docstrings. Three exceptions: a one-line `Invoked by <where>` note on code that a framework, orchestrator, or magic method calls; one class doc of at most two lines; and tool directives (`noqa`, `type: ignore`, `eslint-disable`). A docstring a framework reads at runtime (a Swagger summary, CLI help, a tool description) is data: pass it as an explicit argument such as `@ns.doc(description=...)`, never just delete it. A file you touch is left comment-free.
- New REST endpoints subclass `api.endpoint.Endpoint` (CRUD groups, `backend/api/endpoints/`) or `api.action.Action` (verb operations, `backend/api/actions/<slug>/<verb>.py`) — the base owns routing, auth, and response envelopes; handlers never build them. A controller declares no path of its own: mount it in `backend/api/routes.py`, the single table every URL comes from — a class under either directory that the table forgets makes that module refuse to import, naming it, rather than 404-ing at runtime. Legacy module-level Namespaces are being migrated onto this contract.
- A feature that introduces a new concept adds its term to [VOCABULARY.md](VOCABULARY.md).

## Git workflow

1. Branch from `main`: `git checkout -b feature/your-feature`.
2. Keep the diff lean — smallest change that works, zero residue (MANIFESTO P5, P8).
3. Open a PR describing the change and the evidence behind it.
4. The unit suite must be green. Merging and releasing are always maintainer-manual.

## Security

Read [SECURITY.md](SECURITY.md) before touching credentials, tool execution, or network surfaces. Never commit secrets — credentials live in the encrypted vault, never in files.
