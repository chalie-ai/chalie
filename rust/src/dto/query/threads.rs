//! v1: the query args the thread surface reads beyond `type`/`channel`.

/// `?q=&archived=&project=` on `GET /api/threads/all`
/// (`endpoints/threads.py:109-111`, `:234`). `archived` accepts only `0`/`1`,
/// else `400 "archived must be 0 or 1"`; `project` is `uncategorised` or an
/// integer id, else the same 400. `type` is `ThreadScope.from_query()`.
#[laravel::query]
pub struct ThreadListQuery {
    #[default = 1]
    pub page: u32,
    #[default = 20]
    pub limit: u32,
    pub q: Option<String>,
    pub archived: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

/// `?id[]=` repeated — `GET /api/threads/batch` (`actions/threads/batch.py:44`).
/// v1 keeps the numeric entries and drops the rest. `type` rides
/// `ThreadScope.from_query()`.
#[laravel::query]
pub struct ThreadBatchQuery {
    #[serde(rename = "id[]")]
    pub id: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

/// `?type=` on the thread actions that are not addressed by channel:
/// archive, project, rename, settings, queue.
#[laravel::query]
pub struct ThreadActionQuery {
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

/// `?type=` or `?channel=` on `GET /api/threads/read/{id}` and
/// `DELETE /api/threads/{id}` — v1 `ThreadScope.turn_target()`.
#[laravel::query]
pub struct TurnTargetQuery {
    pub channel: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
