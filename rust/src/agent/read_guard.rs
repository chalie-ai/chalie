// v1: backend/abilities/_read_guard.py

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::params::truthy;
use super::paths::resolve;
use super::result::ToolResult;

/// v1 `_TARGET_KEYS` — the first truthy one wins, in this order.
pub const TARGET_KEYS: [&str; 3] = ["source", "path", "url"];

/// v1 `ReadAbility.NAME` / `WriteFileAbility.NAME` / `EditFileAbility.NAME`. Those
/// three ability classes are a later wave; their NAMEs are wire values that do not
/// move, so the guard names them here and the wave that ports them re-points these.
pub const READ: &str = "read";
pub const WRITE_FILE: &str = "write_file";
pub const EDIT_FILE: &str = "edit_file";

/// The two `MessageProcessor` facts the guard reads: `mp.channel` and `mp.turn_id`.
/// v1 treats a negative turn id as "no turn was allocated" and bypasses.
pub struct Processor {
    pub channel: String,
    pub turn_id: i64,
}

/// One `tool_calls` row as the guard reads it. v1 walks `ToolCall.by_turn(...)` off
/// the model; the v2 query layer is a later wave, so the caller maps its rows into
/// this: `done` is v1's `row.state == ToolCall.DONE`, and `params` is the stored
/// JSON already parsed — v1 parses it per row and treats a decode failure as
/// no-match, which is exactly what `None` does here.
pub struct ToolCallRow {
    pub tool_name: String,
    pub done: bool,
    pub params: Option<Value>,
}

/// v1 `models.tool_call.ToolCall.by_turn(mp.channel, mp.turn_id)`.
pub trait TurnToolCalls: Send + Sync {
    fn by_turn(&self, channel: &str, turn_id: i64) -> Vec<ToolCallRow>;
}

/// The guard: has this turn read `target`, and has nothing changed it since?
/// `None` means allowed. v1 answers `None` for no processor, for an empty file
/// (nothing to preserve) and for a turn that was never allocated.
pub fn read_guard(
    mp: Option<&Processor>,
    target: &Path,
    log: &dyn TurnToolCalls,
) -> Option<ToolResult> {
    let mp = mp?;
    if target.is_file() && target.metadata().is_ok_and(|m| m.len() == 0) {
        return None;
    }
    if mp.turn_id < 0 {
        laravel::report(laravel::Error::msg(
            "read guard: processor has no allocated turn — guard bypassed",
        ));
        return None;
    }

    let mut last_read: Option<usize> = None;
    let mut stale_by: Option<usize> = None;
    let rows = log.by_turn(&mp.channel, mp.turn_id);
    for (index, row) in rows.iter().enumerate() {
        let is_read = row.tool_name == READ && row.done;
        let is_change = (row.tool_name == WRITE_FILE || row.tool_name == EDIT_FILE) && row.done;
        if !(is_read || is_change) || !row_matches(row, target) {
            continue;
        }
        if is_read {
            last_read = Some(index);
            stale_by = None;
        } else {
            stale_by = Some(index);
        }
    }

    if last_read.is_none() {
        return Some(ToolResult::err(
            &format!("You must read {} before modifying it.", target.display()),
            "read-required",
            Some(format!(
                "call the '{READ}' tool on {} first, then retry",
                target.display()
            )),
            Vec::new(),
            Map::new(),
        ));
    }

    if let Some(stale_by) = stale_by.map(|index| &rows[index]) {
        return Some(ToolResult::err(
            &format!(
                "{} has changed since you last read it — your own '{}' call modified it earlier in this turn.",
                target.display(),
                stale_by.tool_name
            ),
            "read-required",
            Some(format!(
                "call the '{READ}' tool on {} again to see the current content, then retry",
                target.display()
            )),
            Vec::new(),
            Map::new(),
        ));
    }

    None
}

/// v1 `_row_matches` — the params blob names the file under `source`, `path` or
/// `url`; a non-dict, a blank value or an unresolvable path never matches.
fn row_matches(row: &ToolCallRow, target: &Path) -> bool {
    let Some(params) = row.params.as_ref().and_then(Value::as_object) else {
        return false;
    };
    let Some(raw) = TARGET_KEYS
        .iter()
        .filter_map(|key| params.get(*key))
        .find(|value| truthy(value))
        .and_then(Value::as_str)
    else {
        return false;
    };
    // v1 `Path(raw).expanduser().resolve() == target`; the `ValueError | OSError`
    // arm is the plain text compare.
    match expanduser(raw) {
        Some(expanded) => resolve(&expanded) == target,
        None => raw == target.to_string_lossy(),
    }
}

/// v1 `Path.expanduser()` — `~` and `~/…` take HOME; with no HOME Python leaves the
/// path alone, which is the `Some(raw)` arm.
fn expanduser(raw: &str) -> Option<PathBuf> {
    if raw == "~" || raw.starts_with("~/") {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        return Some(if raw == "~" {
            home
        } else {
            home.join(raw.trim_start_matches("~/"))
        });
    }
    Some(PathBuf::from(raw))
}
