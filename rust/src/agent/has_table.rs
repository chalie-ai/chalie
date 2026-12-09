// v1: backend/contracts/has_table.py

/// v1 `HasTable` — the one-method contract that lets the query engine render SQL
/// against a concrete table. v1 needs it because a model that forgets to override
/// `get_table()` must fail loudly; in Rust the `#[model(table = "…")]` derive puts
/// the table on the type at compile time, so this trait is what a NON-model row
/// source (a hand-written join, a view, a later-wave report query) declares to be
/// queryable the same way.
///
/// v1 declares it as a classmethod on a `@runtime_checkable Protocol`; a trait with
/// no receiver is the same shape — it is resolved by type, never through an
/// instance.
pub trait HasTable {
    fn get_table() -> String;
}
