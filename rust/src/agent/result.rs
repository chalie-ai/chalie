// v1: backend/abilities/_result.py

use std::io;
use std::path::Path;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const READ_CAP_CHARS: usize = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Success,
    Error,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

pub fn truncate(text: &str, limit: usize, words: bool, suffix: &str) -> (String, bool) {
    if words {
        let units: Vec<&str> = text.split_whitespace().collect();
        if units.len() <= limit {
            return (units.join(" "), false);
        }
        return (format!("{}{suffix}", units[..limit].join(" ")), true);
    }
    if text.chars().count() <= limit {
        return (text.to_string(), false);
    }
    let kept: String = text.chars().take(limit).collect();
    (format!("{kept}{suffix}"), true)
}

pub fn payload_text(payload: &Value) -> String {
    match payload.as_str() {
        Some(text) => text.to_string(),
        None => payload.to_string(),
    }
}

pub fn line_per_line(value: &Value) -> Value {
    match value {
        Value::String(text) if text.contains('\n') => Value::Array(
            text.split('\n')
                .map(|line| Value::String(line.to_string()))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(line_per_line).collect()),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, item)| (key.clone(), line_per_line(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `tmp_path_prefix` is v1's `services.tmp_storage.TMP_PATH_PREFIX` — supplied by the caller.
pub fn download(payload: &Value, name: &str, tmp_path_prefix: &str) -> io::Result<String> {
    let text = match payload.as_str() {
        Some(text) => text.to_string(),
        None => serde_json::to_string_pretty(&line_per_line(payload))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
    };
    let digest = Sha256::digest(text.as_bytes());
    let hash: String = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        .chars()
        .take(16)
        .collect();
    let path = format!("{tmp_path_prefix}{name}_{hash}.md");
    std::fs::write(&path, text)?;
    Ok(format!(
        "Result is too large. Result saved at {path}. Use read again with offset and length to read it in smaller chunks."
    ))
}

#[derive(Clone, Debug)]
pub struct ToolResult {
    pub status: Status,
    pub body: Value,
    pub meta: Map<String, Value>,
    pub code: Option<String>,
    pub hint: Option<String>,
    pub valid: Vec<String>,
    pub rich: Option<Map<String, Value>>,
}

impl ToolResult {
    /// v1 `__post_init__`. Its `isinstance` guards are assertions rather than
    /// branches: hitting one is a caller bug, which is what v1's ValueError and
    /// TypeError mean, and the message text is kept.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        status: Status,
        body: Value,
        meta: Map<String, Value>,
        code: Option<String>,
        hint: Option<String>,
        valid: Vec<String>,
        rich: Option<Map<String, Value>>,
    ) -> Self {
        debug_assert!(
            matches!(body, Value::String(_) | Value::Object(_) | Value::Array(_)),
            "ToolResult.body must be str | dict | list, got {}",
            type_name(&body)
        );
        for (key, value) in &meta {
            debug_assert!(
                matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_)),
                "ToolResult.meta[{key:?}] must be a scalar (str/int/float/bool), got {}",
                type_name(value)
            );
        }
        debug_assert!(
            status != Status::Error || code.as_deref().is_some_and(|code| !code.is_empty()),
            "an error ToolResult must carry a non-empty code"
        );
        debug_assert!(
            status != Status::Success || code.is_none(),
            "a success ToolResult must not carry a code"
        );

        Self {
            status,
            body,
            meta,
            code,
            hint,
            valid,
            rich,
        }
    }

    pub fn ok(body: Value, rich: Option<Map<String, Value>>, meta: Map<String, Value>) -> Self {
        Self::new(Status::Success, body, meta, None, None, Vec::new(), rich)
    }

    pub fn no_results(hint: Option<String>, meta: Map<String, Value>) -> Self {
        Self::err("No results found.", "no-results", hint, Vec::new(), meta)
    }

    pub fn err(
        message: &str,
        code: &str,
        hint: Option<String>,
        valid: Vec<String>,
        meta: Map<String, Value>,
    ) -> Self {
        Self::new(
            Status::Error,
            Value::String(message.to_string()),
            meta,
            Some(code.to_string()),
            hint,
            valid,
            None,
        )
    }

    pub fn not_found(target: &Path) -> Self {
        Self::err(
            &format!("No such file or directory: {}", target.display()),
            "not-found",
            Some("pass an absolute path to an existing file or directory.".to_string()),
            Vec::new(),
            Map::new(),
        )
    }

    pub fn permission_denied(verb: &str, target: &Path, exc: &io::Error, hint: &str) -> Self {
        Self::err(
            &format!("Permission denied {verb} {}: {exc}", target.display()),
            "permission-denied",
            Some(hint.to_string()),
            Vec::new(),
            Map::new(),
        )
    }

    pub fn path_os_error(
        verb: &str,
        target: &Path,
        exc: &io::Error,
        code: &str,
        hint: &str,
    ) -> Self {
        Self::err(
            &format!("Could not {verb} {}: {exc}", target.display()),
            code,
            Some(hint.to_string()),
            Vec::new(),
            Map::new(),
        )
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_i64() || n.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}
