// v1: backend/abilities/_review_window.py
// `Result<_, ToolResult>` is v1's `X | ToolResult` union: the error arm IS the
// payload the model reads, and `?` is what makes a bag or a tool read like the
// Python. `ToolResult` is 296 bytes, so clippy wants it boxed; boxing it would put
// an unwrap in every ability's error path for a copy on a cold path. `expect` not
// `allow`: if `ToolResult` ever shrinks, the gate tells us to delete this line.
#![expect(clippy::result_large_err, reason = "v1 returns the envelope by value")]

//
// The poster child for code-style.md idiom 1: v1 wrote `review_tool_calls` and
// `review_transcript` twice, they diverged, and this base was extracted to own the
// whole flow once (docstring: "This base owns the WHOLE flow"). In Rust the flow is
// a default method on `ReviewWindowAbility` that a concrete review tool CANNOT
// replace — it fills in `buffer`, `bound`, `fetch` and `row`, nothing else. No
// `code="error"` appears anywhere, as in v1.

use std::collections::HashMap;
use std::error::Error;
use std::fmt;

use laravel::time::{Timestamp, ToSpan, civil, tz};
use serde_json::{Map, Value};

use super::ability::{Ability, Call};
use super::params::{ParamBag, Params};
use super::paths::py_repr;
use super::result::ToolResult;

/// v1 `_ISO_HINT` — the one ISO example surfaced so a weak model can self-correct.
pub const ISO_HINT: &str = "use an ISO timestamp, e.g. 2026-04-07T14:30:00+00:00";

/// v1 `Keys.date_time`, the key both review tools require.
pub const DATE_TIME: &str = "date_time";

/// v1 `_buffer` default — `review_tool_calls` keeps a frozen ±5.
pub const DEFAULT_BUFFER_MINUTES: i64 = 5;

/// v1 `TimeFormatterService.local(..., fmt="%Y-%m-%d %H:%M:%S")` in `_ts`.
pub const LOCAL_TIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// v1 catches `sqlite3.Error` and answers LOUDLY — a corrupt or dropped table must
/// never look like an empty window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryFailed(pub String);

impl fmt::Display for QueryFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for QueryFailed {}

/// v1 `ReviewWindowParamsBag` — the base's own input contract. A concrete tool with
/// an extended bag (v1's `review_transcript`, which adds a clamped buffer and a
/// channel toggle) implements this on its own bag type and overrides `parse_bag`.
pub trait ReviewWindowParams {
    fn date_time(&self) -> &str;
}

/// v1 `contracts/params/review_window_params_bag.py::ReviewWindowParamsBag`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewWindowParamsBag {
    pub date_time: String,
}

impl ParamBag for ReviewWindowParamsBag {
    fn from_params(params: &Map<String, Value>) -> Result<Self, ToolResult> {
        Ok(Self {
            date_time: Params::new(params).require_str(DATE_TIME)?,
        })
    }
}

impl ReviewWindowParams for ReviewWindowParamsBag {
    fn date_time(&self) -> &str {
        &self.date_time
    }
}

/// v1 `TimeFormatterService.local` — renders a stored timestamp in the person's
/// timezone. `services::locale` implements it for every `Locale` (blanket impl),
/// so a caller supplies `&*shared_locale()`; UTC until the first heartbeat, per
/// D17. The `duration`/`ago` halves of that v1 service are still unported.
pub trait LocalTime: Send + Sync {
    fn local(&self, created_at: &str, format: &str) -> Option<String>;
}

pub trait ReviewWindowAbility: Ability {
    /// v1 `ACTION_REQUIRED = {"": ("date_time",)}` — the action-less key makes the
    /// dispatcher pre-gate reject a missing anchor as `missing-params` BEFORE the
    /// policy gate. Inherited unchanged by both concrete tools.
    ///
    /// Named `review_action_required`, not `action_required`: a sub-trait that
    /// re-declares a name the parent `Ability` already declares makes `x.method()`
    /// ambiguous for every concrete tool that implements both. A concrete tool
    /// bridges with one line in its `impl Ability`:
    /// `ReviewWindowAbility::review_action_required(self)`.
    fn review_action_required(&self) -> HashMap<String, Vec<String>> {
        let mut actions = HashMap::new();
        actions.insert(String::new(), vec![DATE_TIME.to_string()]);
        actions
    }

    /// v1 `Ability.PARAMS` — which bag the dispatch seam builds for this tool.
    fn parse_bag<'a>(
        &self,
        params: &'a Map<String, Value>,
    ) -> Result<Box<dyn ReviewWindowParams + 'a>, ToolResult> {
        Ok(Box::new(ReviewWindowParamsBag::from_params(params)?))
    }

    /// v1 `run(params: TBag)` — the whole flow, in one place, non-overridable: a
    /// concrete review tool fills in `parse_bag`, `buffer`, `bound`, `fetch` and
    /// `row` and cannot reach any of the steps between them. Bridged from the
    /// tool's one-line `impl Ability::run`
    /// (`ReviewWindowAbility::review_run(self, params, call)`); same name-collision
    /// reason as `review_action_required`.
    fn review_run(&self, params: &Value, _call: &mut Call<'_>) -> ToolResult {
        let empty = Map::new();
        let object = params.as_object().unwrap_or(&empty);
        let bag = match self.parse_bag(object) {
            Ok(bag) => bag,
            Err(result) => return result,
        };
        self.run_window(bag.as_ref())
    }

    /// The body v1's base owns: residue guard, half-window, anchor parse, window
    /// bounds, ONE windowed query, the empty-window answer, then the rows.
    fn run_window(&self, params: &dyn ReviewWindowParams) -> ToolResult {
        // 1. Residue guard — the dispatch path cannot get here blank (the bag's
        //    `require_str` rejects it); a directly constructed bag must not reach
        //    the parser with nothing.
        let date_time = params.date_time().trim();
        if date_time.is_empty() {
            return ToolResult::err(
                "A date_time anchor is required.",
                "missing-params",
                Some(ISO_HINT.to_string()),
                Vec::new(),
                Map::new(),
            );
        }

        // 2. Half-window — a subclass hook; validation lives in the bag, so this is
        //    always an integer.
        let buffer = self.buffer(params);

        // 3. Anchor. v1's `parse_utc` returns the `datetime.min` sentinel on garbage
        //    rather than raising; `None` is the same signal here.
        let Some(anchor) = parse_utc(date_time) else {
            return ToolResult::err(
                &format!("Could not understand the timestamp {}.", py_repr(date_time)),
                "invalid-time",
                Some(ISO_HINT.to_string()),
                Vec::new(),
                Map::new(),
            );
        };

        // 4. Window, in the format the subclass's own table stores `created_at` in.
        let Some(moment) = signed_minutes(anchor, buffer) else {
            return ToolResult::err(
                &format!("Could not understand the timestamp {}.", py_repr(date_time)),
                "invalid-time",
                Some(ISO_HINT.to_string()),
                Vec::new(),
                Map::new(),
            );
        };
        let (lo, hi) = (self.bound(moment.0), self.bound(moment.1));

        // 5. Fetch — the ONE windowed query, wrapped so a corrupt or dropped table is
        //    a loud `query-failed`, never a silent empty window.
        let records = match self.fetch(&lo, &hi, params) {
            Ok(records) => records,
            Err(error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[{}] window query failed for date_time={}: {error}",
                    self.name(),
                    py_repr(date_time)
                )));
                return ToolResult::err(
                    &format!("query-failed: {error}"),
                    "query-failed",
                    Some("the conversation store could not be read; try again.".to_string()),
                    Vec::new(),
                    Map::new(),
                );
            }
        };

        // 6. Empty window — loud, with a hint that says what to try next.
        if records.is_empty() {
            return ToolResult::no_results(
                Some(self.empty_hint(date_time, buffer)),
                window_meta(date_time, buffer),
            );
        }

        // 7. Rows, one per record through the subclass hook; `ordinal` is 1-based and
        //    IS the `iter` column the tables do not have.
        let rows: Vec<Value> = records
            .iter()
            .enumerate()
            .map(|(index, record)| self.row(record, index + 1))
            .collect();
        let mut meta = window_meta(date_time, buffer);
        meta.insert("count".to_string(), Value::from(rows.len()));
        ToolResult::ok(Value::Array(rows), None, meta)
    }

    // ── Subclass hooks ────────────────────────────────────────────────────────

    /// v1 `_buffer` — the half-window in minutes; `review_tool_calls` keeps this 5.
    fn buffer(&self, _params: &dyn ReviewWindowParams) -> i64 {
        DEFAULT_BUFFER_MINUTES
    }

    /// v1 `_bound` — one window bound, in the SAME text format the subclass's table
    /// stores `created_at` in. A bound in a different format matches NOTHING silently:
    /// `' '` (0x20) sorts below `'T'` (0x54). The default is v1's `isoformat()`.
    fn bound(&self, moment: Timestamp) -> String {
        let utc = moment.to_zoned_datetime(tz::TimeZone::UTC);
        format!("{}+00:00", utc.datetime())
    }

    /// v1 `_fetch` — the ONE windowed SELECT returning rows whose `created_at` falls
    /// in `[lo, hi]`. It reports only a query failure; the base answers it loudly.
    fn fetch(
        &self,
        lo: &str,
        hi: &str,
        params: &dyn ReviewWindowParams,
    ) -> Result<Vec<Value>, QueryFailed>;

    /// v1 `_row` — one fetched record as the structured row the model sees.
    fn row(&self, record: &Value, ordinal: usize) -> Value;

    // ── Shared helpers ────────────────────────────────────────────────────────

    /// v1 `_empty_hint`.
    fn empty_hint(&self, date_time: &str, buffer: i64) -> String {
        format!(
            "No records found within ±{buffer} minutes of {date_time}. Try a different timestamp."
        )
    }

    /// v1 `_ts` — local rendering when the formatter can do it, else the raw leading
    /// 19 characters of the stored value.
    fn ts(&self, created_at: Option<&Value>, local: &dyn LocalTime) -> String {
        let raw = match created_at {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
        };
        if raw.is_empty() {
            return String::new();
        }
        match local.local(&raw, LOCAL_TIME_FORMAT) {
            Some(local) if !local.is_empty() => local,
            _ => raw.chars().take(19).collect(),
        }
    }
}

/// v1's `anchor ± timedelta(minutes=buffer)`, as a (lo, hi) pair. `None` is v1's
/// `OverflowError` on an absurd anchor — v1 lets that crash the turn.
fn signed_minutes(anchor: Timestamp, buffer: i64) -> Option<(Timestamp, Timestamp)> {
    let span = buffer.abs().minutes();
    let lo = if buffer >= 0 {
        anchor.checked_sub(span).ok()?
    } else {
        anchor.checked_add(span).ok()?
    };
    let hi = if buffer >= 0 {
        anchor.checked_add(span).ok()?
    } else {
        anchor.checked_sub(span).ok()?
    };
    Some((lo, hi))
}

/// v1's `anchor=` / `buffer=` meta kwargs.
fn window_meta(date_time: &str, buffer: i64) -> Map<String, Value> {
    let mut meta = Map::new();
    meta.insert("anchor".to_string(), Value::String(date_time.to_string()));
    meta.insert("buffer".to_string(), Value::from(buffer));
    meta
}

/// v1 `services.time_utils.parse_utc`. It never raises: it normalises the SQLite
/// `"YYYY-MM-DD HH:MM:SS"` shape, tries a full offset-aware instant, then a naive
/// civil datetime or date read as UTC. `None` is v1's `PARSE_SENTINEL`.
pub fn parse_utc(value: &str) -> Option<Timestamp> {
    let normalized = value.trim().replace(' ', "T").replace('Z', "+00:00");
    if let Ok(moment) = normalized.parse::<Timestamp>() {
        return Some(moment);
    }
    if let Ok(moment) = normalized.parse::<civil::DateTime>() {
        return moment
            .to_zoned_datetime(tz::TimeZone::UTC)
            .ok()
            .map(|zdt| zdt.timestamp());
    }
    let day = normalized.parse::<civil::Date>().ok()?;
    day.to_zoned_datetime(tz::TimeZone::UTC)
        .ok()
        .map(|zdt| zdt.timestamp())
}
