// v1: backend/abilities/_ability.py

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::result::{Status, ToolResult};
use super::vocabulary::AbilityCategory;

pub const ACT_SUMMARY: &str = "act_summary";

pub const ACT_SUMMARY_DESCRIPTION: &str = "A ~3-10 word summary of what this specific tool call does, shown to the user as a tooltip (e.g. \"Searching for laptops in Malta\", \"Looking up the weather in London\").";

pub const FOLLOW_UP_BLOCK: &str = "[follow_up_instruction]\n{text}\n[end:follow_up_instruction]";

pub const UNKNOWN_TOOL: &str = "Unknown tool: {tool_name}";

pub fn follow_up_block(text: &str) -> String {
    FOLLOW_UP_BLOCK.replace("{text}", text)
}

pub fn unknown_tool(tool_name: &str) -> String {
    UNKNOWN_TOOL.replace("{tool_name}", tool_name)
}

pub fn act_summary_property() -> Value {
    json!({ "type": "string", "description": ACT_SUMMARY_DESCRIPTION })
}

/// v1's `Ability.__init__(mp)` state — `tool_call_id` and `telemetry` live on the
/// instance there; `active_tools` is `getattr(mp, "active_tools", None)`, so `None`
/// covers both "no message processor" and "no roster on it".
#[derive(Debug, Default)]
pub struct Call<'a> {
    pub tool_call_id: Option<i64>,
    pub telemetry: Option<Value>,
    pub active_tools: Option<&'a mut Vec<String>>,
}

pub trait Ability: Send + Sync {
    /// v1 `NAME`.
    fn name(&self) -> String;

    /// v1 `DISCOVERABLE`.
    fn discoverable(&self) -> bool {
        true
    }

    /// v1 `SEARCHABLE_AS`.
    fn searchable_as(&self) -> Vec<String> {
        Vec::new()
    }

    /// v1 `CATEGORY` — `None` keeps the ability out of the `find_tools` menu.
    fn category(&self) -> Option<AbilityCategory> {
        None
    }

    /// v1 `type(instance).__name__`, named in the registry's load errors.
    fn class_name(&self) -> String {
        std::any::type_name_of_val(self)
            .rsplit("::")
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// v1 tests `isinstance(ability, DelegateAbility)`; the delegate base is a
    /// later wave, so it reports itself through this.
    fn is_delegate(&self) -> bool {
        false
    }

    /// v1 `ACTION_REQUIRED`.
    fn action_required(&self) -> HashMap<String, Vec<String>> {
        HashMap::new()
    }

    /// v1 `VERBATIM`.
    fn verbatim(&self) -> Vec<String> {
        Vec::new()
    }

    /// v1 `UNTRUSTED_CONTENT`.
    fn untrusted_content(&self) -> HashMap<String, String> {
        HashMap::new()
    }

    fn get_summary(&self) -> String;

    fn get_examples(&self) -> Vec<String>;

    fn get_search_tooltip(&self) -> String;

    fn get_parameters(&self) -> Map<String, Value>;

    fn run(&self, params: &Value, call: &mut Call<'_>) -> ToolResult;

    fn follow_up(&self, tr: &ToolResult, action: Option<&str>) -> String {
        if tr.status != Status::Success {
            return String::new();
        }
        let nudge = self.get_follow_up(tr);
        let steer = self
            .untrusted_content()
            .get(action.unwrap_or_default())
            .cloned()
            .unwrap_or_default();
        if steer.is_empty() {
            nudge
        } else {
            format!("{nudge}\n\n{steer}").trim().to_string()
        }
    }

    fn get_follow_up(&self, _tr: &ToolResult) -> String {
        String::new()
    }

    /// v1 `@typing.final get_input_schema`.
    fn get_input_schema(&self) -> Value {
        json!({
            "name": self.name(),
            "description": self.get_summary(),
            "input_schema": inject_framework_fields(self.get_parameters()),
        })
    }

    /// v1 `_append_active` — the roster is the message processor's, so it is borrowed in.
    fn append_active(&self, call: &mut Call<'_>, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let Some(active) = call.active_tools.as_mut() else {
            return;
        };
        for name in names {
            if !active.contains(name) {
                active.push(name.clone());
            }
        }
    }

    fn classify_action(&self, _params: &Value) -> Option<String> {
        None
    }

    /// v1 `@classmethod enrich_rich_payload`.
    fn enrich_rich_payload(&self, payload: Map<String, Value>) -> Map<String, Value> {
        payload
    }
}

/// v1 `_inject_framework_fields`.
pub fn inject_framework_fields(parameters: Map<String, Value>) -> Map<String, Value> {
    let mut schema = parameters;

    let mut properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    properties.insert(ACT_SUMMARY.to_string(), act_summary_property());
    schema.insert("properties".to_string(), Value::Object(properties));

    let mut required = schema
        .get("required")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !required.iter().any(|v| v.as_str() == Some(ACT_SUMMARY)) {
        required.push(Value::String(ACT_SUMMARY.to_string()));
    }
    schema.insert("required".to_string(), Value::Array(required));

    schema
}
