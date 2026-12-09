//! The search result formatter — v1 `backend/tools/search/render.py` (70).
//!
//! A pure formatter: results in caller order, one XML-ish block each, and the only
//! thing it defends against is a record-boundary token inside a field.

use serde_json::Value;

/// v1 sentinel for an empty list (`render.py:53`) — deliberately without
/// `<result index=`, so a caller can tell "nothing found" from "one odd result".
pub const NO_RESULTS: &str = "No results found.";

/// v1 `_neutralize` (`render.py:28-39`): a title or summary containing the literal
/// `<result …>`/`</result>` would be read by the model as a record delimiter and
/// corrupt its parse of the block. Only those two tokens are escaped — every other
/// `<`/`>` (code snippets, math, `List<int>`) is left intact so the summary stays
/// readable.
pub fn neutralize(text: &str) -> String {
    text.replace("</result>", "<\\/result>")
        .replace("<result", "<\\result")
}

/// v1's `str(r.get(field) or "")` (`render.py:60-62`): a non-string is coerced, an
/// absent or empty value is the empty string. Never a placeholder.
fn field(row: &Value, key: &str) -> String {
    match row.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(value @ (Value::Number(_) | Value::Array(_) | Value::Object(_))) => value.to_string(),
    }
}

/// v1 `render_records` (`render.py:40-71`): 1-based `index` attributes in the order
/// the caller merged the providers, blocks joined by `"\n"`, and no truncation of our
/// own — that happened upstream in `transformers::cap_result_fields`.
#[must_use]
pub fn render_records(results: &[Value]) -> String {
    if results.is_empty() {
        return NO_RESULTS.into();
    }
    results
        .iter()
        .enumerate()
        .map(|(index, row)| {
            format!(
                "<result index=\"{}\">\ntitle: {}\nurl: {}\nsummary: {}\n</result>",
                index + 1,
                neutralize(&field(row, "title")),
                field(row, "url"),
                neutralize(&field(row, "summary"))
            )
        })
        .collect::<Vec<String>>()
        .join("\n")
}
