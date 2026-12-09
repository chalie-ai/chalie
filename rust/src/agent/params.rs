// v1: backend/contracts/params/param_bag.py
// `Result<_, ToolResult>` is v1's `X | ToolResult` union: the error arm IS the
// payload the model reads, and `?` is what makes a bag or a tool read like the
// Python. `ToolResult` is 296 bytes, so clippy wants it boxed; boxing it would put
// an unwrap in every ability's error path for a copy on a cold path. `expect` not
// `allow`: if `ToolResult` ever shrinks, the gate tells us to delete this line.
#![expect(clippy::result_large_err, reason = "v1 returns the envelope by value")]

//
// Code-style.md idiom 4: v1's `ParamBag` is an ABC whose value is not `from_params`
// but the shared validator set every concrete bag inherits. Rust has no static
// inheritance, so the validators hang off the params map (`Params`) and the ABC's
// one abstract method becomes the `ParamBag` trait. A concrete bag therefore never
// re-states a validator or its error text.

use serde_json::{Map, Value};

use super::result::ToolResult;

/// v1 `ParamBag.from_params(params) -> ParamBag | ToolResult`. v1's union becomes
/// `Result`: the error arm is the same `ToolResult` envelope the dispatcher shows
/// the model, and `?` in a concrete bag does the early return v1 writes by hand.
pub trait ParamBag: Sized {
    fn from_params(params: &Map<String, Value>) -> Result<Self, ToolResult>;
}

/// Python truthiness — v1 `bool(value)` on the handler's `error` key
/// (`_capability.py`) and on `ParamBag.flag`. One copy for both siblings.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::String(text) => !text.is_empty(),
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

/// The shared validators, v1's `@staticmethod` set.
pub struct Params<'a>(pub &'a Map<String, Value>);

impl<'a> Params<'a> {
    pub const fn new(params: &'a Map<String, Value>) -> Self {
        Self(params)
    }

    /// v1 `_missing` — `received` is the pipe-joined key list so a weak model can
    /// see what it actually sent.
    pub fn missing(&self, key: &str) -> ToolResult {
        let received = self.received();
        ToolResult::err(
            &format!("Required parameter '{key}' is missing."),
            "missing-params",
            Some(format!("pass '{key}' (received: {received})")),
            vec![key.to_string()],
            Map::new(),
        )
    }

    /// v1 `"|".join(params.keys()) or "none"`.
    fn received(&self) -> String {
        let joined = self
            .0
            .keys()
            .map(String::as_str)
            .collect::<Vec<&str>>()
            .join("|");
        if joined.is_empty() {
            "none".to_string()
        } else {
            joined
        }
    }

    /// v1 `require_str` — a blank string is a missing one; the value comes back stripped.
    pub fn require_str(&self, key: &str) -> Result<String, ToolResult> {
        let value = self.0.get(key).and_then(Value::as_str).unwrap_or_default();
        if value.trim().is_empty() {
            return Err(self.missing(key));
        }
        Ok(value.trim().to_string())
    }

    /// v1 `require_int` — `opt_int` then `_missing` on `None`.
    pub fn require_int(&self, key: &str, lo: i64) -> Result<i64, ToolResult> {
        self.opt_int(key, lo)?.ok_or_else(|| self.missing(key))
    }

    /// v1 `require_str_list`.
    pub fn require_str_list(&self, key: &str) -> Result<Vec<String>, ToolResult> {
        let Some(items) = self.0.get(key).and_then(Value::as_array) else {
            let received = self.received();
            return Err(ToolResult::err(
                &format!("Required parameter '{key}' must be a non-empty list."),
                "missing-params",
                Some(format!(
                    "pass '{key}' as a list of strings (received: {received})"
                )),
                vec![key.to_string()],
                Map::new(),
            ));
        };
        if items.is_empty() {
            let received = self.received();
            return Err(ToolResult::err(
                &format!("Required parameter '{key}' must be a non-empty list."),
                "missing-params",
                Some(format!(
                    "pass '{key}' as a list of strings (received: {received})"
                )),
                vec![key.to_string()],
                Map::new(),
            ));
        }
        let mut out = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            match item.as_str() {
                Some(item) => out.push(item.to_string()),
                None => {
                    return Err(ToolResult::err(
                        &format!("'{key}' item at index {index} must be a string."),
                        "invalid-param",
                        Some(format!("pass '{key}' as a list of strings.")),
                        Vec::new(),
                        Map::new(),
                    ));
                }
            }
        }
        Ok(out)
    }

    /// v1 `opt_str`.
    pub fn opt_str(&self, key: &str) -> Result<Option<String>, ToolResult> {
        let Some(value) = self.0.get(key) else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        match value.as_str() {
            Some(text) => Ok(Some(text.to_string())),
            None => Err(ToolResult::err(
                &format!("'{key}' must be text."),
                "invalid-param",
                Some(format!("pass '{key}' as a string.")),
                Vec::new(),
                Map::new(),
            )),
        }
    }

    /// v1 `opt_int` — a float or a bool is not an int to v1, so not to us either.
    pub fn opt_int(&self, key: &str, lo: i64) -> Result<Option<i64>, ToolResult> {
        let Some(value) = self.0.get(key) else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        let numeric = match value {
            Value::Number(_) if value.as_i64().is_some() => value.as_i64(),
            _ => None,
        };
        let Some(numeric) = numeric else {
            return Err(ToolResult::err(
                &format!("'{key}' must be an integer."),
                "invalid-param",
                Some(format!("pass '{key}' as an integer ≥ {lo}.")),
                Vec::new(),
                Map::new(),
            ));
        };
        if numeric < lo {
            return Err(ToolResult::err(
                &format!("'{key}' must be an integer ≥ {lo}."),
                "invalid-param",
                Some(format!("got {numeric}; pass at least {lo}.")),
                Vec::new(),
                Map::new(),
            ));
        }
        Ok(Some(numeric))
    }

    /// v1 `str_default`.
    pub fn str_default(&self, key: &str, default: &str) -> Result<String, ToolResult> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(default.to_string()),
            Some(value) => match value.as_str() {
                Some(text) => Ok(text.to_string()),
                None => Err(ToolResult::err(
                    &format!("'{key}' must be text."),
                    "invalid-param",
                    Some(format!("pass '{key}' as a string.")),
                    Vec::new(),
                    Map::new(),
                )),
            },
        }
    }

    /// v1 `flag` — Python truthiness, not `is_some()`.
    pub fn flag(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(truthy)
    }

    /// v1 `bool_default` — a string is accepted only as "true"/"false".
    pub fn bool_default(&self, key: &str, default: bool) -> Result<bool, ToolResult> {
        let Some(value) = self.0.get(key) else {
            return Ok(default);
        };
        if value.is_null() {
            return Ok(default);
        }
        if let Value::Bool(flag) = value {
            return Ok(*flag);
        }
        if let Some(text) = value.as_str() {
            match text.trim().to_lowercase().as_str() {
                "true" => return Ok(true),
                "false" => return Ok(false),
                _ => {}
            }
        }
        Err(ToolResult::err(
            &format!("'{key}' must be a boolean."),
            "invalid-param",
            Some(format!("pass '{key}' as true or false.")),
            Vec::new(),
            Map::new(),
        ))
    }

    /// v1 `clamp_int` — accepts int, float (truncated) or a numeric string, then
    /// clamps into `lo..=hi`; it never rejects a value for being out of range.
    pub fn clamp_int(&self, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, ToolResult> {
        let Some(value) = self.0.get(key) else {
            return Ok(default);
        };
        if value.is_null() {
            return Ok(default);
        }
        let numeric = match value {
            Value::Number(_) if value.as_i64().is_some() => value.as_i64(),
            Value::Number(_) => value.as_f64().map(|n| n as i64),
            Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        };
        let Some(numeric) = numeric else {
            return Err(ToolResult::err(
                &format!("'{key}' must be a number."),
                "invalid-param",
                Some(format!("pass a number between {lo} and {hi}.")),
                Vec::new(),
                Map::new(),
            ));
        };
        Ok(numeric.max(lo).min(hi))
    }
}
