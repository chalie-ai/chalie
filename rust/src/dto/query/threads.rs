use super::{pagination, positive};

/// v1 `Endpoint::_handle_all` for the threads feed: `page`/`limit` are raw
/// strings so v1's `400 "Invalid pagination"` on an unreadable value survives.
#[laravel::query]
pub struct ThreadListQuery {
    pub channel: Option<String>,
    pub page: Option<String>,
    pub limit: Option<String>,
    pub q: Option<String>,
    pub archived: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

impl ThreadListQuery {
    /// v1 `ThreadsEndpoint.max_limit = 120` (`api/endpoints/threads.py:62`). The
    /// clamp and the malformed-value 400 are `super::pagination` — the crate's
    /// only implementation of `Endpoint::_handle_all`.
    pub const MAX_LIMIT: u32 = 120;
    pub const DEFAULT_LIMIT: i64 = 20;
    pub const MESSAGE: &str = "Invalid pagination";

    pub fn window(&self) -> laravel::Result<(u32, u32, u32)> {
        pagination(
            self.limit.as_deref(),
            self.page.as_deref(),
            Self::DEFAULT_LIMIT,
            Self::MAX_LIMIT,
            Self::MESSAGE,
        )
    }
}

/// The slice of a thread one read returns — v1 tip `api/thread_page.py:20-22`
/// `ThreadPage`, the dataclass its `serialize()` takes as two optionals.
///
/// `limit` is the number of the thread's newest turn-openers to answer, `None`
/// being EVERY turn of the thread: v1 has NO server-side default, and the "5" in
/// the upstream commit message is what the web client asks for, not a bound the
/// server applies. `before` is a transcript row id the window must sit below.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadPage {
    pub limit: Option<i64>,
    pub before: Option<i64>,
}

/// The two paging arguments a thread read takes, and the one parse they share.
///
/// Both reads page a thread the same way — v1 tip calls `ThreadPage.from_query()`
/// in `api/endpoints/threads.py:82` (the single read) and in
/// `api/actions/threads/batch.py:26` (the batch) — so the parse is one default
/// method on this trait rather than a per-handler repetition: an implementor only
/// names where its own two arguments live.
pub trait Paged {
    fn limit(&self) -> Option<&str>;

    fn before(&self) -> Option<&str>;

    /// v1 `ThreadPage.from_query` (`api/thread_page.py:26-29`): each argument is
    /// checked on its own name, so `?limit=x&before=y` reports `limit` first.
    fn page(&self) -> laravel::Result<ThreadPage> {
        Ok(ThreadPage {
            limit: positive("limit", self.limit())?,
            before: positive("before", self.before())?,
        })
    }
}

/// `GET /api/threads/{id}` — v1 `ThreadScope.turn_target()` plus
/// `ThreadPage.from_query()`.
#[laravel::query]
pub struct TurnTargetQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub limit: Option<String>,
    pub before: Option<String>,
}

impl Paged for TurnTargetQuery {
    fn limit(&self) -> Option<&str> {
        self.limit.as_deref()
    }

    fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }
}

/// `GET /api/threads/batch` — the same paging over every thread the `id[]` list
/// names, once each (v1 `ThreadsBatch.get`: one `ThreadPage` for the whole page).
#[laravel::query]
pub struct ThreadBatchQuery {
    pub channel: Option<String>,
    #[serde(rename = "id[]")]
    pub id: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub limit: Option<String>,
    pub before: Option<String>,
}

impl Paged for ThreadBatchQuery {
    fn limit(&self) -> Option<&str> {
        self.limit.as_deref()
    }

    fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }
}

#[laravel::query]
pub struct ThreadActionQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

/// `GET /api/turns/{id}` — v1 tip `api/endpoints/turns.py:17-22` `_fields()`.
///
/// The route takes NO scope: a turn addresses itself, because its id is the
/// transcript row that opens it and that row carries its own channel. `fields`
/// is the whitelist of tool-call argument names the chips may carry; absent or
/// empty means the chips carry no arguments at all.
#[laravel::query]
pub struct TurnFieldsQuery {
    pub fields: Option<String>,
}

impl TurnFieldsQuery {
    /// v1 `_fields`: split on `,`, drop the empty pieces — so `?fields=,,` and no
    /// `fields` at both answer no field — and every remaining entry must be a
    /// parameter name. Anything else is a 400 naming them, in the order given:
    /// `"fields must be parameter names: <comma-joined bad entries>"`.
    pub fn fields(&self) -> laravel::Result<Vec<String>> {
        let asked = self
            .fields
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .filter(|entry| !entry.is_empty())
            .collect::<Vec<&str>>();

        let bad = asked
            .iter()
            .filter(|entry| !is_parameter_name(entry))
            .copied()
            .collect::<Vec<&str>>();

        if !bad.is_empty() {
            laravel::abort!(
                400,
                format!("fields must be parameter names: {}", bad.join(", "))
            );
        }

        Ok(asked.iter().map(|entry| (*entry).to_owned()).collect())
    }
}

/// v1 tip `api/endpoints/turns.py:14` `_FIELD = re.compile(r"[a-z_][a-z0-9_]*")`,
/// matched whole (`fullmatch`). A character class of ASCII letters, digits and
/// the underscore, so no crate-wide regex dependency is needed for it — and the
/// empty entry is rejected, as `fullmatch` rejects it.
fn is_parameter_name(entry: &str) -> bool {
    let mut characters = entry.chars();

    match characters.next() {
        Some(first) if first == '_' || first.is_ascii_lowercase() => {}
        _ => return false,
    }

    characters.all(|character| {
        character == '_' || character.is_ascii_lowercase() || character.is_ascii_digit()
    })
}
