// TEMPORARY smoke check for the agent spine — deleted right after it runs.
use std::collections::HashMap;
use std::sync::Arc;

use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use app::agent::ability::{Ability, Call};
use app::agent::params::{ParamBag, Params};
use app::agent::registry::Registry;
use app::agent::result::ToolResult;
use app::agent::review_window::{QueryFailed, ReviewWindowAbility, ReviewWindowParams};
use app::agent::vocabulary::AbilityCategory;

struct Watch;

impl Ability for Watch {
    fn name(&self) -> String {
        "watch".to_string()
    }
    fn get_summary(&self) -> String {
        "one line".to_string()
    }
    fn get_examples(&self) -> Vec<String> {
        vec!["watch".to_string()]
    }
    fn get_search_tooltip(&self) -> String {
        "watch it".to_string()
    }
    fn get_parameters(&self) -> Map<String, Value> {
        json!({"type": "object", "properties": {"action": {"type": "string"}}})
            .as_object()
            .unwrap()
            .clone()
    }
    fn category(&self) -> Option<AbilityCategory> {
        Some(AbilityCategory::System)
    }
    fn run(&self, _params: &Value, _call: &mut Call<'_>) -> ToolResult {
        ToolResult::ok(Value::String("ran".to_string()), None, Map::new())
    }
}

struct Rows(Vec<Value>);

impl Ability for Rows {
    fn name(&self) -> String {
        "review_demo".to_string()
    }
    fn get_summary(&self) -> String {
        "sum".to_string()
    }
    fn get_examples(&self) -> Vec<String> {
        Vec::new()
    }
    fn get_search_tooltip(&self) -> String {
        "t".to_string()
    }
    fn get_parameters(&self) -> Map<String, Value> {
        Map::new()
    }
    fn category(&self) -> Option<AbilityCategory> {
        Some(AbilityCategory::System)
    }
    fn action_required(&self) -> HashMap<String, Vec<String>> {
        ReviewWindowAbility::review_action_required(self)
    }
    fn run(&self, params: &Value, call: &mut Call<'_>) -> ToolResult {
        ReviewWindowAbility::review_run(self, params, call)
    }
}

impl ReviewWindowAbility for Rows {
    fn buffer(&self, _params: &dyn ReviewWindowParams) -> i64 {
        30
    }
    fn bound(&self, moment: Timestamp) -> String {
        moment.to_string()
    }
    fn fetch(
        &self,
        lo: &str,
        hi: &str,
        _params: &dyn ReviewWindowParams,
    ) -> Result<Vec<Value>, QueryFailed> {
        eprintln!("  fetch bounds: {lo} .. {hi}");
        Ok(self.0.clone())
    }
    fn row(&self, record: &Value, ordinal: usize) -> Value {
        json!({"iter": ordinal, "id": record})
    }
}

fn main() {
    let mut call = Call::default();

    // Registry holds Arc<dyn Ability> and dispatches by calling the method.
    let registry = Registry::load(vec![Arc::new(Watch) as Arc<dyn Ability>]).expect("load");
    let out = registry
        .get("watch")
        .expect("found")
        .run(&json!({"action": "x"}), &mut call);
    println!("registry dispatch: {:?}", out.body);
    println!(
        "input schema keys: {:?}",
        registry.get("watch").unwrap().get_input_schema()["input_schema"]["required"]
    );

    // Validators: the one ladder, called from a bag.
    let bad = json!({"action": ""}).as_object().unwrap().clone();
    println!(
        "missing-params: {:?}",
        Params::new(&bad).require_str("action").err().map(|e| (
            e.code.clone(),
            e.meta.get("valid").cloned(),
            e.hint.clone()
        ))
    );
    let clamped =
        Params::new(&json!({"n": "47"}).as_object().unwrap().clone()).clamp_int("n", 5, 1, 15);
    println!("clamp_int(47 -> 1..=15): {clamped:?}");
    println!(
        "bool_default(\"FALSE\"): {:?}",
        Params::new(&json!({"f": " FALSE "}).as_object().unwrap().clone()).bool_default("f", true)
    );

    // The review-window base owns the flow; the child declares buffer/bound/fetch/row.
    let rows = Rows(vec![json!(1), json!(2)]);
    let bag = <app::agent::review_window::ReviewWindowParamsBag as ParamBag>::from_params(
        &json!({"date_time": "2026-12-08 09:00"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .expect("bag");
    let hit = rows.run_window(&bag);
    println!(
        "hit status={:?} body={} meta={}",
        hit.status,
        hit.body,
        Value::Object(hit.meta.clone())
    );
    println!(
        "action_required: {:?}",
        Ability::action_required(&rows).get("").cloned()
    );

    let none = Rows(Vec::new());
    let miss = none.run_window(&bag);
    println!("no-results code={:?} hint={:?}", miss.code, miss.hint);

    let broken = RowsBroken;
    let err = broken.run_window(&bag);
    println!("query-failed code={:?} body={:?}", err.code, err.body);

    let bad_anchor = json!({"date_time": "not a time"})
        .as_object()
        .unwrap()
        .clone();
    let bag2 =
        <app::agent::review_window::ReviewWindowParamsBag as ParamBag>::from_params(&bad_anchor)
            .expect("bag2");
    let err = rows.run_window(&bag2);
    println!("invalid-time body={:?}", err.body);
}

struct RowsBroken;

impl Ability for RowsBroken {
    fn name(&self) -> String {
        "review_broken".to_string()
    }
    fn get_summary(&self) -> String {
        "sum".to_string()
    }
    fn get_examples(&self) -> Vec<String> {
        Vec::new()
    }
    fn get_search_tooltip(&self) -> String {
        "t".to_string()
    }
    fn get_parameters(&self) -> Map<String, Value> {
        Map::new()
    }
    fn category(&self) -> Option<AbilityCategory> {
        Some(AbilityCategory::System)
    }
    fn action_required(&self) -> HashMap<String, Vec<String>> {
        ReviewWindowAbility::review_action_required(self)
    }
    fn run(&self, params: &Value, call: &mut Call<'_>) -> ToolResult {
        ReviewWindowAbility::review_run(self, params, call)
    }
}

impl ReviewWindowAbility for RowsBroken {
    fn fetch(
        &self,
        _lo: &str,
        _hi: &str,
        _params: &dyn ReviewWindowParams,
    ) -> Result<Vec<Value>, QueryFailed> {
        Err(QueryFailed("no such table: transcript".to_string()))
    }
    fn row(&self, _record: &Value, _ordinal: usize) -> Value {
        Value::Null
    }
}
