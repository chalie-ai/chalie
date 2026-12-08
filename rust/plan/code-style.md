# Code style — abstraction, traits, hierarchy

Decision **63**. Binding on every lane, every pass. Verdict before the code: the Rust tree
currently declares **zero traits across 157 files** and dispatches with `if`/`match`. That is
the shape Dylan explicitly does not want, and it gets worse with every wave, so it is fixed at
the source (this file) rather than in review.

## Why (measured, not opinion)

| measure | v1 Python | v2 Rust today |
|---|---|---|
| `ABC` classes | 13 files | — |
| `abstractmethod` count | `capabilities/base.py` 9 · `abilities/_ability.py` 6 · `_review_window.py` 3 · `contracts/has_table.py` 3 · `param_bag.py` 2 · `_delegate.py` 2 · `_registry.py` 1 | — |
| `trait` declarations | — | **0** |
| `def system_prompt` | 14 in `backend/configs/channels/` | — |
| …of which compose from the parent | **1** — `artifact.py:41` does `f"{super().system_prompt}\n\n" + extra` | — |
| …of which rebuild the prompt from scratch | **13** | — |
| `if` / `match` density, worst files | — | `http/rest.rs` 26 / 9 · `http/system.rs` 11 / 4 · `http/actions/threads.rs` 11 / 3 · `vault.rs` 10 / 3 |

v1's inheritance was half-applied: `super().__init__` is used in 16 of the 17 channel configs,
but the *behaviour* method is overridden wholesale. Rust lets us make composition the only
option — so we do.

## The four idioms, in order of preference

### 1. Template method — one base, children declare only the delta
This is the `Class B::Z() { parent::Z(); append }` case. The base never exists in two places.

```rust
pub trait Prompted {
    // the ONE place the base prompt is written
    fn system_prompt(&self) -> String {
        let mut s = self.base_prompt().to_string();
        for extra in self.prompt_extra() { s.push('\n'); s.push_str(extra); }
        s
    }
    fn base_prompt(&self) -> &'static str;   // required
    fn prompt_extra(&self) -> Vec<&'static str> { Vec::new() }
}
```
A channel that needs `Y = X + something` implements `prompt_extra` only. It *cannot* lose the
base — that is the point. Porting the 14 `configs/channels/*.py` files lands here.

### 2. Base struct + explicit parent call, when there is real shared state
```rust
pub struct AbilityBase { pub name: &'static str, /* shared state */ }
impl AbilityBase {
    pub fn system_prompt(&self) -> String { /* base body */ }
}
pub struct CodeAgent { pub base: AbilityBase, /* delta state */ }
impl CodeAgent {
    pub fn system_prompt(&self) -> String {
        let mut s = self.base.system_prompt();      // parent::Z()
        s.push_str(self.extra_instructions());      // the extract piece
        s
    }
}
```
Use `impl Deref for X { type Target = AbilityBase }` when a child wants the base's methods
without naming `self.base` twelve times.

### 3. Trait objects for registries, never `match kind`
The ability registry, capability registry, providers, channels and MCP clients are all open
sets that grow per release. They hold `Arc<dyn Ability>` / `Box<dyn Provider>` and dispatch by
calling the method. Adding an ability = adding a type + one registration line.

### 4. Traits with default bodies for cross-cutting behaviour (replaces v1 mixins)
`WithRetry`, `WithTimeout`, `WithBudget`, `HasTable`, `ParamBag`. A default method wraps
`self.call()`. This is where v1's `contracts/has_table.py` and `contracts/params/param_bag.py`
go. Siblings that repeat more than ~10 lines lift into a trait default or a base struct.

## Prohibited

- `match`/`if` chains that branch on a type tag to choose *behaviour*. Type tags are allowed
  for closed wire shapes (DTOs, enums) — never for behaviour variants.
- God structs with a `kind: String` field plus per-kind `Option` soup.
- Copying a base prompt/body/error string into a sibling instead of composing it.
- Re-declaring ORM boilerplate per model. `#[model(table = "…")]` is the base: keep explicit
  `table =`, keep `Timestamp` columns, put shared query logic in a trait, not in each handler.
- A `501` stub handler that pretends to work. Unported stays `abort!(501, …)`.

## Lane rule

If a like-for-like port forces a shape that fights this file, do **not** stop and do **not**
silently violate it: append the fork (v1 `file:line`, what Rust shape you used, why) to
`rust/plan/agent-style-forks.md`. Dylan reviews that file later. Only the lane's owner writes
it.
