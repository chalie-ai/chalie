use laravel::Enum;
use laravel::db::{self, FromRow};
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallState {
    Started,
    Done,
    Error,
}

#[model(table = "tool_calls")]
pub struct ToolCall {
    pub id: i64,
    pub transcript_id: i64,
    pub tool_name: String,
    #[default]
    pub params: Option<db::Json<serde_json::Value>>,
    #[default]
    pub result: Option<String>,
    #[default]
    pub summary: Option<String>,
    pub created_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    #[default]
    pub state: ToolCallState,
}

/// The two reads of a tool call the API answers from, and the one join both of
/// them need. They live here, on the model, for the same reason v1 puts them on
/// `ToolCall` (`models/tool_call.py:62-113`): the chips a turn read carries and
/// the record an opened row reads are the same row seen at two widths, and the
/// delegate lookup is one bounded window, not something each handler may
/// re-derive.
// Same reason as `TranscriptRead`: these are the framework's async queries, awaited
// where they are made. Logged as a fork in `rust/plan/agent-style-forks.md`.
#[allow(async_fn_in_trait)]
pub trait ToolCallRead {
    /// v1 `ToolCall.chips` (`models/tool_call.py:87-97`, added by 7c41a42b) —
    /// the row a turn read carries, at the width a step's summary line needs:
    /// the action's name, its summary, its lifecycle, and of its arguments ONLY
    /// the fields named in `fields`, picked out by SQLite. No `result` is read
    /// at all; the full call is read by [`ToolCallRead::detail`] when its own
    /// row is opened.
    ///
    /// A field that the call was not made with still comes back, as SQL `NULL`,
    /// exactly as v1's `json_object(name, json_extract(params, '$."name"'))`
    /// answers it — the whitelist never drops a key the caller asked for.
    async fn chips(channel: &str, turn: i64, fields: &[String]) -> laravel::Result<Vec<Call>>;

    /// v1 `TurnSerializerService.tool_call` (`services/turn_serializer_service.py:344-360`):
    /// one call's full record, `result` included.
    async fn detail(id: i64) -> laravel::Result<Option<Detail>>;

    /// v1 `ToolCall.by_turn` (`models/tool_call.py:62-70`): every call of one
    /// turn, oldest first — what a `web_browse` call's page list walks.
    async fn by_turn(channel: &str, turn: i64) -> laravel::Result<Vec<Child>>;
}

/// A chip: v1's `chips()` row. `params` arrives already trimmed to the
/// whitelisted fields — the selection is in the SELECT list, never a filter
/// applied afterwards in Rust.
#[derive(Debug, Clone, FromRow)]
pub struct Call {
    pub id: i64,
    pub transcript_id: i64,
    pub tool_name: String,
    pub summary: Option<String>,
    pub state: String,
    pub ended_at: Option<Timestamp>,
    pub params: Option<String>,
    pub child: Option<String>,
    pub child_turn: Option<i64>,
    pub child_state: Option<String>,
    pub child_open: Option<i64>,
}

/// The full record of one call, `result` included — what an opened row reads.
#[derive(Debug, Clone, FromRow)]
pub struct Detail {
    pub id: i64,
    pub tool_name: String,
    pub params: Option<String>,
    pub result: Option<String>,
    pub summary: Option<String>,
    pub state: String,
    pub created_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub child: Option<String>,
    pub child_turn: Option<i64>,
    pub child_state: Option<String>,
    pub child_open: Option<i64>,
}

/// One call of a delegate turn, in the width its parent's page list reads.
#[derive(Debug, Clone, FromRow)]
pub struct Child {
    pub tool_name: String,
    pub params: Option<String>,
    pub result: Option<String>,
}

/// The argument trim v1 does inside SQLite — `json_object(?, json_extract(params,
/// ?), …)` over only the fields the request named (`models/tool_call.py:95`). A
/// field the call was not made with still answers `null`, and asking for no field
/// at all answers `{}`. Ours reads the stored column and trims here, because
/// `db::query!` binds every hole and never splices SQL text: a per-field
/// `json_extract` cannot be built at a length only the request knows. The wire
/// payload is identical; the only difference is that the full column is read.
pub fn trimmed_params(raw: Option<&str>, fields: &[String]) -> String {
    let stored: Value = raw
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_else(|| Value::Object(Map::new()));

    let mut trimmed = Map::new();
    for field in fields {
        trimmed.insert(
            field.clone(),
            stored.get(field).cloned().unwrap_or(Value::Null),
        );
    }

    Value::Object(trimmed).to_string()
}

impl ToolCallRead for ToolCall {
    async fn chips(channel: &str, turn: i64, fields: &[String]) -> laravel::Result<Vec<Call>> {
        // The CTE is `Transcript.delegate_turns` (`models/transcript.py:225-242`)
        // including its `_CHILD_ROW_LAG` (`transcript.py:9`, one minute): a
        // child's input row may land AFTER the call's `ended_at`, so the upper
        // bound is `datetime(ended_at, '+1 minute')`. The two execution reads key
        // on `fc`, a row source: SQLite resolves a bare name in a subquery only
        // against tables, never against a select-list alias, so the previous form
        // failed to prepare (`no such column: child`).
        Ok(db::query!(
            "WITH first_child AS (
                SELECT tc.id AS call_id, tr.channel AS child, tr.turn_id AS child_turn
                FROM tool_calls tc
                JOIN transcript tr ON tr.id = (
                    SELECT t2.id FROM transcript t2
                    WHERE t2.tool_call_id = CAST(tc.id AS TEXT)
                        AND t2.channel LIKE 'delegate:%'
                        AND t2.created_at >= tc.created_at
                        AND (tc.ended_at IS NULL
                            OR t2.created_at <= datetime(tc.ended_at, '+1 minute'))
                    ORDER BY t2.id ASC LIMIT 1)
             )
             SELECT tc.id AS id, tc.transcript_id AS transcript_id,
                tc.tool_name AS tool_name,
                COALESCE(tc.summary, '') AS summary, tc.state AS state,
                tc.ended_at AS ended_at,
                tc.params AS params,
                fc.child AS child, fc.child_turn AS child_turn,
                (SELECT te.state FROM turn_executions te WHERE te.channel = fc.child
                    AND te.turn_id = fc.child_turn ORDER BY te.id DESC LIMIT 1) AS child_state,
                (SELECT COUNT(*) FROM turn_executions te WHERE te.channel = fc.child
                    AND te.turn_id = fc.child_turn AND te.ended_at IS NULL) AS child_open
             FROM tool_calls tc
             JOIN transcript tr ON tr.id = tc.transcript_id
             LEFT JOIN first_child fc ON fc.call_id = tc.id
             WHERE tr.channel = {channel} AND tr.turn_id = {turn}
             ORDER BY tc.id ASC"
        )
        .select_as::<Call>()
        .await?
        .into_iter()
        .map(|mut call| {
            call.params = Some(trimmed_params(call.params.as_deref(), fields));
            call
        })
        .collect())
    }

    async fn detail(id: i64) -> laravel::Result<Option<Detail>> {
        // The same bounded delegate window as the chips, so the per-call read and
        // the chips agree by construction. v1 skips the lookup for anything that
        // is not a watchable delegate ability
        // (`AbilityRegistry.is_watchable_delegate`); the channel test does it
        // instead, since only a delegate turn is ever stamped with `tool_call_id`
        // on a `delegate:%` channel. A call with no child row keeps every `fc`
        // column NULL, which is v1's "simply absent".
        db::query!(
            "WITH first_child AS (
                SELECT tc.id AS call_id, tr.channel AS child, tr.turn_id AS child_turn
                FROM tool_calls tc
                JOIN transcript tr ON tr.id = (
                    SELECT t2.id FROM transcript t2
                    WHERE t2.tool_call_id = CAST(tc.id AS TEXT)
                        AND t2.channel LIKE 'delegate:%'
                        AND t2.created_at >= tc.created_at
                        AND (tc.ended_at IS NULL
                            OR t2.created_at <= datetime(tc.ended_at, '+1 minute'))
                    ORDER BY t2.id ASC LIMIT 1)
             )
             SELECT tc.id AS id, tc.tool_name AS tool_name, tc.params AS params,
                tc.result AS result, tc.summary AS summary, tc.state AS state,
                tc.created_at AS created_at, tc.ended_at AS ended_at,
                fc.child AS child, fc.child_turn AS child_turn,
                (SELECT te.state FROM turn_executions te WHERE te.channel = fc.child
                    AND te.turn_id = fc.child_turn ORDER BY te.id DESC LIMIT 1) AS child_state,
                (SELECT COUNT(*) FROM turn_executions te WHERE te.channel = fc.child
                    AND te.turn_id = fc.child_turn AND te.ended_at IS NULL) AS child_open
             FROM tool_calls tc
             LEFT JOIN first_child fc ON fc.call_id = tc.id
             WHERE tc.id = {id}"
        )
        .select_one_as::<Detail>()
        .await
    }

    async fn by_turn(channel: &str, turn: i64) -> laravel::Result<Vec<Child>> {
        db::query!(
            "SELECT tc.tool_name AS tool_name, tc.params AS params, tc.result AS result
             FROM tool_calls tc JOIN transcript tr ON tr.id = tc.transcript_id
             WHERE tr.channel = {channel} AND tr.turn_id = {turn} ORDER BY tc.id ASC"
        )
        .select_as::<Child>()
        .await
    }
}
