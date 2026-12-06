# Configuration and Identity — five config layers, one account, zero user columns
LOAD-WHEN: designing `rust/src/config/`, the identity migration, sessions/cookies/TLS, the vault, or filesystem layout
RELATED: decisions.md #2 #13 #17 #19 #21, upgrade.md, desktop.md, security-mcp.md, api.md
SOURCE: §12.13 (847-880), §12.14 (881-908)

## Config today — measured at `cf9fa264` (ops inventory `~/notes/chalie-port/15-ops-build-crosscutting.md` §2)
| fact | number |
|---|---|
| `os.environ` / `os.getenv` call sites, whole backend | **9**, in 7 files |
| distinct env vars read | **5** — `CHALIE_ORT_INTRA_THREADS`, `CODEX_BIN`, `CODEX_HOME`, plus `OPENAI_API_KEY` / `PATH` only in tests and `abilities/bash.py` |
| `.env` files in the repo | **0** — and no `python-dotenv` in the 62 pinned deps |
| CLI flags that configure the process | **2** — `--port` (31025), `--host` (0.0.0.0) |
| keys carried by `runtime_config` | **2** — `port`, `host` |
- §5's "config files replacing runtime_config" replaces **a 15-line dict carrying two values**; §3's "feature switches → feature flags" has no existing mechanism to replace.
- Config actually lives in five layers: **(1)** the two CLI flags, defaults **duplicated in three places** — `run.py:33-34`, `workers/rest_api_worker.py:24-25`, the `Dockerfile` `CMD`; **(2)** `runtime_config.py`, a module-level dict with four production call sites; **(3)** `backend/configs/` — **25 files, 1,671 lines** of `ProcessorConfig` subclasses (16 channel modules, 1,069 lines over a 227-line base) plus 9 enum modules — **code, must stay code**: porting it into `src/config/` turns 1,671 typed lines into untyped runtime data (Rust consts or a static registry); **(4)** six DB-backed runtime tables (Keep, below); **(5)** `file_mapper_service.py` — **293 lines, 39 path helpers, 16 constants**, all anchored at `Path(__file__).resolve().parents[2]`, docstring verbatim *"Canonical file-system layout for Chalie. Hard-coded, no env overrides."* — `data/`, `data/secure/`, `data/models/`, `data/documents/`, `code_agent_workspace`, `resources/`, frontend `dist/`, `VERSION`, `credentials.json` are all **inside the install directory**; no profile dir, no XDG/AppData concept, no override.
- **That layout line is the biggest obstacle to a shipped binary and what actually gates Windows/Linux** (→ decisions.md #13): they are a filesystem-layout problem first and an identity problem never. Fix = one `CHALIE_HOME` variable defaulting to a profile directory plus `src/config/filesystem.rs` replacing the 39 classmethods — a **redesign, not a port**, needing its own line in the ladder.

## Three traps in the config path
- **No config cache exists to invalidate.** Every `Setting.get_value` is a fresh SELECT, memo nowhere. A Rust config layer resolving values at boot **silently changes behaviour**: `Setting.get_bool(SSL_ENABLED)` currently reflects a change made seconds ago, while `_deployment_origins()` deliberately does **not** (resolved once at app construction — which is why `PUT /api/system/network` ends in `request_restart()`). Decision 17's write-path mechanism must respect which reads are live and which are boot-resolved.
- **`settings.value_type` is decorative** — a label nothing enforces: 7 of the 10 live rows are `string`, including `voice_enabled` and `thinking_level_override`, semantically boolean and enum. **No machine-readable definition of the settings surface exists anywhere in the repo**, so a typed Rust config struct must re-derive the 10 live keys by hand: that table is a **pass-1A deliverable**, not an afterthought.
- **Vault KDF parameters must be constants, never env.** `vault_service.py` (545 lines) pins `pbkdf2_sha256`, 600,000 iterations, 12-byte nonce, 32-byte DEK, `0o700`/`0o400` modes, retention 6. A wrong iteration count arriving from env **silently invalidates every existing vault**. Drift found while verifying: **27** `vault_backup_*.json` files in the live install against a retention of 6 — pruning only fires on a DEK write, so the ceiling has not been holding across upgrades.

## Absorb (clean) / Keep (domain state — Laravel must not take it into `src/config/`)
- Absorb: the two CLI flags → `Env` + the server's listen config; `contracts/constants/auth.py` (4 constants — cookie name, 30-day TTL, `auth_session:` prefix, 10-per-60s login limit) → `src/config/session.rs` + `rate_limit::attempt("login", …)`; the three hand-rolled security headers → `SecurityHeaders`; `MAX_CONTENT_LENGTH = 50 MB` → request limits; `ProxyFix` → `TrustProxies`/`TrustHosts`; worker/scheduler registration → `#[schedule::tasks]` + `queue:work`.
- Keep: `settings`; `tool_configs` (26 rows / 5 namespaces live, **18 vault-sealed blobs**, **no sensitivity column — encryption is a per-caller convention**, unlike `settings` where it is a column); `providers`; `mcp_client_servers`; `policy` (493 rows live, 5 channels × 131 permissions; v2 seeds idempotently from **249 triples compiled into the seeder** — the JSON asset is gone, 6 Dec); `vault_config`/`vault_secrets`.
- Ambiguous → **decision 17**: `deployment_domain` and `ssl_enabled` are DB rows only so the System page can change them and restart; in Laravel CORS and TLS are config and middleware concerns.


## Pointers — what this chunk no longer holds
Identity today, the three surfaces to fix in the port, and the corrections to §12.2/§12.4 → identity.md.
