# Current State & Ground Rules
LOAD-WHEN: starting any task; you need the baseline commit, the governing rules, or the branch/commit rule
RELATED: INDEX.md, decisions.md, upstream-drift.md, ladder.md
SOURCE: §0 (16-33), §1 baseline + port-forward (34-52, 77-90), §15.8 (1407-1413), §16.4 (1445-1451)

## Ground rules — Dylan, 2 Dec 2026
- Rule 1, the Laravel way: where Chalie hand-rolled something because Python had no equivalent, use Laravel's built-in and delete the custom code. Laravel-native wins unless it breaks the product.
- Rule-1 reflex: if we wrote it, assume Laravel has it; check before porting it. Boilerplate is the part that stops needing tests.
- Broken is fine for now: first iterations are skeleton only; nothing runs from `rust/` until a later pass moves code out and wires it in.
- Track the baseline: everything anchored to one commit; port forward from it as `rc-1.4.0` and `main` move.
- Target version v2.0.0.
- Deletion is the point (Dylan, 2 Dec): "we drop a lot of custom code and essentially just do a bunch of boilerplate instead." Three named headline systems — mypy strict mode + gate apparatus, the custom ORM and hand-rolled SQL, hand-rolled threading/queue orchestration — all measured → python-surface.md §2.4.

## Locked by Dylan, 2 Dec 2026
| question | locked answer | consequence |
|---|---|---|
| DB engine (§4) | B — stay on SQLite | no native `full_text` / `db::search` / `vector()`; FTS5 + six `vec0` companions survive as raw SQL inside migrations; `SearchExpanderService` and `indexed_at` cursors port rather than disappear; portable single-file DB is a hard v2 requirement → database.md |
| Identity (§4) | promote `master_account` → `users` | Laravel auth, `Authenticated<User>`, policies, password reset, `remember_token` native; no custom guard for the account itself |
| Wire contract (§7.4) | go RESTful now | `resource!` replaces the CRUD groups; `-1` create sentinel dies; Rust route surface not diffable route-for-route against Python, so §2.2 becomes a mapping table; chat, Brain and wrapper clients change in the same pass → api.md |

## Baseline & provenance
| field | value |
|---|---|
| Upstream | `https://github.com/chalie-ai/chalie` |
| Default branch | `origin/main` |
| Branch ported from | `origin/rc-1.4.0` |
| Base commit | `cf9fa26443977a3e31ff50f90e2606ea7e7ddf74` |
| Base date | 2026-12-02 10:30:49 +0100 (Dylan Grech) |
| Base subject | Activity button restored in the top bar while subagents run; chat bundle rebuilt |
| Python version at base | `1.4.1` (`VERSION`, `backend/pyproject.toml`) |
| Working location | `/Users/dylangrech/dev/chalie-rust` |
| Working branch | `rc-2.0.0` — the branch Rust code lands on (was `rust-v2-port` while `rust/` was plan-only) → upstream-drift.md §16.3 |
| Code branch rule | commit and push to `rc-2.0.0` after each completed task → upstream-drift.md |
| Checkout kind | git worktree of `/Users/dylangrech/dev/chalie` (`gitdir: .git/worktrees/chalie-rust`) |
- Local `rc-1.4.0` was 42 commits behind `origin/rc-1.4.0` at branching; the base above is the remote tip. Do not re-anchor to the local branch head (`3b0554a0`, v1.4.0).
- Track `rc-1.4.0`, not `main`: `origin/main` is a release branch 262 commits behind, zero ahead; tip `5046b47f`, "release: v1.3.1-beta", 3 Sep 2026, `VERSION` = `1.3.1-beta`. Every port-forward pull comes from `rc-1.4.0`; merging `main` would be a regression.

## Port-forward procedure
- `git fetch origin`
- `git log --oneline cf9fa264..origin/rc-1.4.0` — what landed since our base
- `git rebase origin/rc-1.4.0` — or merge, once `rust/` has commits worth preserving
- `git rev-parse HEAD` — record the new base in the table above; update the Base commit row every rebase
- Python-side changes are re-read against the new base: the schema inventory → python-surface.md and the route table → api.md are the two things that drift.

## Housekeeping, measured
- 5 Dec: spike scratch `~/dev/chalie-lab/rust-spike-0a` deleted on Dylan's word — 1.5 GB, essentially all `target/debug/`, 15 `.sqlite` files plus `vec0.dylib`, two harnesses sharing one warm cache. `~/dev/chalie-lab` 1.8 GB → 241 MB; free space on the mini 53 GiB → 55 GiB. §15's numbers are now citations, not locally reproducible → spike-0a.md.
- `~/.chalie/app/data/code_agent_workspace` is 784 KB; left alone.
- §10's heading and §10.1's preamble both said "twenty-four"; the ledger has been at 27 since §14. Corrected → decisions.md.
- 4 Dec pre-code: `git status --porcelain` → `?? rust/`, HEAD `cf9fa264`, no Rust code. Superseded: `rust/` now carries an untracked skeleton (`Cargo.toml`, `rust-toolchain.toml`, `Makefile`, `src/`, `database/migrations/`, `database/seeders/`) under review by `code_agent #217`; `backend/` untouched.
- The `*:8462` MCP exposure (decision 21) is still unaddressed and was not part of the 5 Dec batch → security-mcp.md.
- Monolith `rust/PORTING_PLAN.md` is retained unmodified only until `code_agent #217` closes pass 1A, then deleted; history keeps it at commit `d7f8dd6a`.
