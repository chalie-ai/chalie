// v1: backend/abilities/_paths.py
// `Result<_, ToolResult>` is v1's `X | ToolResult` union: the error arm IS the
// payload the model reads, and `?` is what makes a bag or a tool read like the
// Python. `ToolResult` is 296 bytes, so clippy wants it boxed; boxing it would put
// an unwrap in every ability's error path for a copy on a cold path. `expect` not
// `allow`: if `ToolResult` ever shrinks, the gate tells us to delete this line.
#![expect(clippy::result_large_err, reason = "v1 returns the envelope by value")]

use std::path::{Component, Path, PathBuf};

use serde_json::Map;

use super::result::ToolResult;

/// v1 `absolute_target(path_str, label="Path")`. A blank path never reaches here:
/// the caller's param bag rejects it with `code=missing-params` first.
pub fn absolute_target(path_str: &str, label: Option<&str>) -> Result<PathBuf, ToolResult> {
    let label = label.unwrap_or("Path");
    let candidate = Path::new(path_str);
    if !candidate.is_absolute() {
        return Err(ToolResult::err(
            &format!("{label} is not absolute: {}.", py_repr(path_str)),
            "invalid-path",
            Some("pass an absolute path (one starting from the filesystem root).".to_string()),
            Vec::new(),
            Map::new(),
        ));
    }
    Ok(resolve(candidate))
}

/// v1 `Path.resolve()`. `std::fs::canonicalize` refuses a path that does not exist
/// yet, which pathlib does not, so a missing tail falls back to a lexical walk.
pub fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(std::path::MAIN_SEPARATOR_STR),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(std::path::MAIN_SEPARATOR_STR);
                }
            }
            Component::Normal(segment) => out.push(segment),
        }
    }
    out
}

/// v1 `{value!r}` — Python's single-quoted repr, which the error text the model reads.
pub fn py_repr(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('\'');
    out
}
