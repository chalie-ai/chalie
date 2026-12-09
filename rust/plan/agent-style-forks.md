# Agent style forks — decisions made without Dylan

Standing rule (decision 63, 9 Dec): where like-for-like porting fights the
traits/composed-inheritance law, the lane does NOT stop and ask. It applies the
Rust-native shape and appends one row here: v1 `file:line`, the Rust shape used,
why. Dylan reviews this file later.

Append format: `| N | date | v1 file:line | Rust shape | why |`

| # | date | v1 | Rust shape used | why |
|---|---|---|---|---|
| 1 | 9 Dec 03:10 | `backend/services/artifact_service.py` (whole) | one `pub struct Artifacts { root: PathBuf }` owning `listed/found/relocated/erased/path`; `Visibility` a closed two-variant enum | v1 has exactly one store class, no siblings, no per-kind dispatch — a trait here would be an interface with one implementer (code-style idiom 2, not 3) |
| 2 | 9 Dec 02:40 | `backend/abilities/_ability.py` + `capabilities/base.py` (13 ABCs) | `Ability` base type with 18 default-body methods; `CapabilityAbility`/`AgentAbility` extend it | 14 `system_prompt` overrides in v1, only ONE composes from the parent — template-method hook makes dropping the base impossible |
| 3 | 9 Dec 00:16 | upstream `3e356f5d` wire rename | `turn_id` -> `thread_id` rename staged as its own commit before pass 16 lands | no frontend exists yet in v2, so it is never cheaper; reversible in one commit — logged as D13 for review |
| 4 | 8 Dec 23:5x | `projects` v1 shape (upsert + `/all`, no GET-by-id) | added `GET /api/projects/{id}` so `POST` can answer 201 with a `Location` | RESTful contract (decision 35) requires an addressable resource before a 201 can carry a Location |
