SOURCE: monolith PORTING_PLAN.md §12.5 689-710. §12.16 turn loop (939-964) moved to turn-loop.md on 6 Dec so each chunk loads under 8 KB; §12.5 and §12.16 now live HERE and THERE, one section each, no duplication. The split is verified value-for-value: 96 value tokens in §12.16 and 52 in §12.5 were re-grepped, and the one paragraph the earlier compression had dropped (the "channel means two unrelated things" hazard) was moved verbatim to channels-media.md. EDITED: prose→bullets, nothing re-measured
LOAD-WITH: turn-loop.md (the act loop itself), providers.md, channels-media.md, memory-search.md §12.6 (skills are dead), ladder.md (pass 7), desktop.md (process contract)

# RUNTIME — agent runtime (§12.5) + turn loop (§12.16)

## §12.5 agent runtime — ~52,000 lines, almost no Laravel shape
| tree | files | lines |
|---|---|---|
| `abilities/` | 68 | 13,690 — 55 concrete abilities + 13 framework modules |
| `services/` | 125 | 22,674 (≈11,000 turn, provider, dispatch, memory, MCP, policy) |
| `capabilities/` | 24 | 5,419 — mail 2,881, ubiquiti 697, telegram 591, home 563, imessage 252 → channels-media.md |
| `contracts/` | 51 | 3,278 — the **tool** DTO layer, not HTTP DTOs |
| `configs/` | 25 | 1,671 — channel prompt configs + 9 enums → channels-media.md |
| `controllers/message_processor.py` | 1 | **1,627 — the ACT loop** |
| `mcp_server/` | 2 | 294 → security-mcp.md; audit note 18-mcp.md |

- Discovery is dynamic, Rust has no equivalent: ability roster is a side effect of import order via `__subclasses__()`; each ability a process-wide singleton re-instantiated per turn. Rust needs an explicit `const` table, a `linkme`/`inventory` linker section, or a build-script scan.
- The 3 load-time validations — missing name, duplicate name, discoverable-without-category — plus the alias-collision raise: re-implement as a boot assertion or `#[test]`; the compiler will not hand them over. Same for the 5 capability plugins: `manifest.yaml` stays as the Brain UI credential-form contract, the `entry_class` string indirection dies.
- **"Channel" means two unrelated things in the code being ported** — the paragraph itself, with its "one audit counts 13 modules, the other 14 configs" caveat, lives verbatim in channels-media.md, because it is about prompt configs and message transports, not the turn runtime. One Rust word must not cover both.
- Tool DTOs are a separate layer from HTTP DTOs: 43 `ParamBag`s; parameter-name registry with key healing; JSON schema generated at exactly one `@typing.final` site that injects `act_summary` into all 55 tools so no subclass can opt out. Most becomes `serde` + `#[derive(Validate)]`; the single non-overridable schema function stays a deliberate convention — Rust will not enforce it either.
- Skills already dead — do not port: 168 files / 5,198 deletions ten hours before the baseline → memory-search.md §12.6.

## §12.16 turn loop — 11,035 lines; the honest answer is rewrite → turn-loop.md
- That whole register is now in turn-loop.md: the nine-service mesh, thread-per-turn → task-per-turn, the process-global `_waiters` map, post-commit frame deferral, cancel-as-a-DB-flag, `finish()`'s conditional UPDATE, `turn_executions` as a `#[model]`, the five numeric bounds, `ContextLimit.recover()`, the append-only prompt, the compaction table split, the wire gate and the two superseded rows. Load turn-loop.md for pass 7.
