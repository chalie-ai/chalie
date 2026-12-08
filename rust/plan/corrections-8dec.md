# Corrections + hazards — 8 Dec (this session)

New chunk, not appended to `corrections.md` (that file is 35,164 B and already over the 8 KB
chunk budget). Numbers here are measured from disk at 05:35 CET, `rc-2.0.0`, HEAD `40bfc01b`
+ uncommitted worktree.

## 1. The rustc ICE in `routes::api` is incremental-cache damage, not a real bug

Reproduced twice by two different agents, identical every time:

```
error: internal compiler error: encountered incremental compilation error
       with evaluate_obligation(...)
query stack: #0 [evaluate_obligation] ... Option<Weak<laravel::db::callbacks::Frame>>: Send
             #1 [typeck_root] type-checking `routes::api`
```

It appears **only while the crate already has a type error in it**. Measured:

- with a damaged cache and 2 `E0425`s present → ICE + 2 errors, exit 101
- `rm -rf target/debug/incremental`, same sources → **no ICE**, 2 errors, 3.74 s, exit 101

So it is downstream noise, not a `Send`/`Sync` defect in `laravel-rust`, and not a rustc bug to
file. Rule for any lane: see that ICE → `rm -rf target/debug/incremental` → read the real errors.
Two lanes lost time to it tonight.

## 2. Every gated route currently 401s — 105 of 108, from three call sites

Not a design question, a wiring gap, and it means **no handler body landed so far has ever
executed**. Chain, each link verified from source:

| Link | Proof |
| --- | --- |
| Vault starts sealed | `src/vault.rs:115` `static CACHE: Mutex<Option<Unlocked>> = Mutex::new(None)`; `:307 unlocked() = cache().is_some()`; `:325 sealed() = !unlocked()` |
| `set_unlocked(true)` is a no-op | `src/vault.rs:317` body is `if !unlocked { cache().take(); }` — its own doc says true cannot conjure key material |
| Auth calls only that no-op | `src/http/auth.rs:49`, `:75` (`true`), `:84` (`false`) |
| Nothing opens the vault | grep `initialize`/`unlock`/`unlock_or_restore`/`lock`/`reset` over `src/`, `database/`, `app.rs` → only `vault.rs` itself and `rust/examples/`. **Zero production call sites** |
| Gate converts sealed → 401 | `src/http/gate.rs:41` `if vault::sealed() { return Ok(false); }` |
| Gate covers almost everything | `src/routes.rs:5` and `:178` mount `gate::gated()` at group level; exactly 3 routes opt out at `:149`/`:152`/`:155` (auth status / register / login) |

v1 parity fix, not invention — `backend/api/user_auth.py`:

- `:122-125` register → `vault.initialize(password); vault.unlock(password)`; the account
  password **is** the master password; on throw v1 answers **500** "Account created but vault
  initialization failed", it does not quietly succeed
- `:213` logout → `get_vault_service().lock()` before destroying the session

So: `initialize`+`unlock` on register, `unlock` on login, `lock()` on logout, and **delete
`set_unlocked` outright** — it is a fake-success shim, and it is the only reason the auth
vertical looked green.

Open product question this exposes: v1 never unlocks at boot and its models raise
`VaultLockedError` when sealed (`models/setting.py:94`, `models/tool_config.py:108,130`), which
is fine for one interactive process. v2's process set is HTTP app + scheduler + queue worker +
Reverb, and a queue worker cannot POST `/api/auth/login`. Boot-time master-secret source:
**decided 8 Dec 08:26 — answer C, there is none.** See ledger row 58.

## 3. Vault crypto is verified, but the gate does not protect it

`cargo run -q --example vault_vectors` → **193 assertions, 193 passed, 0 failed, RESULT: PASS**
(ran it myself twice; once after a forced rebuild). Byte-compatibility with Python v1 against
real `cryptography 50.0.0` output, on `ring 0.17` + `zeroize`, **zero new packages**.

Caveat: `cargo test` runs **0 tests** by decision 34, so those 193 assertions never run in
`make check`. They live only in `rust/examples/vault_vectors.rs`, invoked by hand. A `make vault`
target is the cheap fix; not added.

Two zeroize escapes remain, deliberately unfixed while the lib is red: `vault.rs:260` (`open()`
decrypt buffer is a plain `Vec`) and `:890` (`decrypt()` `.to_vec()` strips `Zeroizing`, needs an
API change).

## 4. My own retraction: route count is 108, my "105" was the artefact

`corrections.md:9` already titled this exact false alarm and I walked into it again on 8 Dec.
Instrument that is correct: `comm` on quoted *path + handler* tuples. Result: **108 at
`40bfc01b`, 108 in the worktree, diff empty** — no lane touched `routes.rs`. The three a naive
`grep "laravel::route::"` misses are chained continuation lines at `routes.rs:148 .get("/status")`,
`:151 .post("/register")`, `:154 .post("/login")`. Split reconciles: 59 GET / 38 POST /
9 DELETE / 2 PUT = 108 from 51 entries.

## 5. Three checkouts, three versions — one more trap

`~/dev/chalie-rust` is a **git worktree of the same repo** (`.git` →
`…/dev/chalie/.git/worktrees/chalie-rust`), so its `backend/` is tracked and is v1 **1.4.1 at the
port base `cf9fa264`** — that is the authoritative reference. `~/dev/chalie` is the same repo on
`rc-1.4.0` at `3b0554a0` (23 Nov), VERSION **1.4.0**, confirmed an ancestor of the port base,
42 commits older. A third state exists: `origin/rc-1.4.0` at **1.4.3**, which is what is deployed
(matches the live `chalie-1.4.3.sqlite`). `ROUTES` table entries: **48 / 51 / 52**. Reading the
stale tree produced two phantom claims that night (a `Skills` surface, `policies/pending`) and one
withdrawn missing-route claim. Diff over `backend/` for `3b0554a0..cf9fa264`: 348 files,
+9,516 / −22,230.

## 6. Census at 05:35 CET, replacing every earlier figure in the ledger

- `501,` stubs in `src/http`: **43** (started 104)
- handler fns `pub async fn` in `src/http`: **123**
- worktree vs `40bfc01b`: **27 files, +3,394 / −195**, plus 4 untracked
  (`rust/examples/`, `rust/plan/vault-vectors/`, `src/http/rest.rs`, `src/http/turns.rs`)
- `cargo check --all-targets`: **exit 101**, 2 errors, both `E0425` in the routes lane
  (`actions/providers.rs:30:27` missing `rest::provider_secret`;
  `endpoints/providers.rs:48:48` `{id}` against a `Params(_id)` binder)
- `cargo fmt --all -- --check`: clean as of 04:04
- 11 routes stay 501 on six unported subsystems (MemoryStore, Telemetry+Prompt, process-local
  write queue, JSON-lines file logger, capability registry, multipart+X.509+restart). None of
  those six has a ladder row.

## 7. Census at 09:00 CET, and the first wire proof

- `501,` stubs in `src/http`: **41** · `pub async fn`: **124** · routes still **108**
- worktree vs `40bfc01b`: **37 files, +4,008 / −223**, plus 5 untracked (`rust/examples/`,
  `rust/plan/vault-vectors/`, `rust/plan/corrections-8dec.md`, `src/http/rest.rs`,
  `src/http/turns.rs`)
- `cargo fmt --all -- --check` **exit 0** and `cargo check --all-targets` **exit 0** at 08:30
- vault harness re-run at 08:35: **193 assertions, 193 passed, 0 failed** (5 kdf, 96 aead,
  15 envelope, 20 backup, 6 negative, 10 live-row, 41 synthetic; `live-backup` 0 — no backup dir
  on that path)
- ledger now runs to **row 58**. It reached **57** in the working copy, not 54 as recorded all day
- plan dir is **51 files / 704 KB**, of which `plan/vault-vectors/` is 148 KB. INDEX still claims
  48 files / 425 KB and is stale in both directions

**First time any ported handler executed on the wire** — probes at 08:59 against the routes
lane's running server (PID 91552, `/tmp/chalie-check/debug/chalie`, started 08:47:55,
`127.0.0.1:8137`, loopback only):

| Probe | Result |
|---|---|
| `GET /api/auth/status` | **200** `{"has_master_account":true,"has_providers":false,"has_session":false,"vault_state":"locked","has_vision_provider":false}` — real SQL counts |
| `GET /api/lists/all` | **401** `{"message":"Unauthorized"}` — gate working |
| `GET /ready` | **200** `{"ready":true}` |
| `GET /api/health` | **404** — health lives at `/ready`, not `/api/health` |
| `POST /api/auth/register` (1-char pw) | **422** `{"message":"The password field must be at least 8 characters.","errors":{…}}` — framework `ValidRequest` fires **before** the 409 master-account check |

Throwaway DB `/tmp/chalie-wire/chalie.sqlite`: **71 tables, 1 user, 14 sessions**.
`initialize()` really wrote `secure/vault_backup_20261208T062834185868.json`, 360 B, mode `0400`.
Replaying the lane's 08:20 cookie jar against the 08:47 boot gave `has_session:false` — cause
undetermined (per-boot `APP_KEY`, invalidated row, or guard not reading the cookie). **No gated
route has ever returned 200**; that is the outstanding proof.

Build hygiene, my fault, measured: `cargo run -- migrate` in the **default** target dir at 08:54
while the lane built in `CARGO_TARGET_DIR=/tmp/chalie-check` produced **33 errors plus the
`Option<Weak<laravel::db::callbacks::Frame>>: Send` ICE**, on sources that were green 24 minutes
earlier. Incremental-cache contention, not source. Rule: one cargo per target dir; on that ICE,
wipe `incremental` and re-read the errors before believing any of them.
