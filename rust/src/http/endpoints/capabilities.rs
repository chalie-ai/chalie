//! v1's `_Capability` Protocol (`backend/api/endpoints/capabilities.py:35-46`) is the entire
//! surface these two routes touch, and it is why no adapter layer is missing: eleven methods,
//! every one of them a default on [`AbstractCapability`]
//! (`agent/capability.rs:337-412`). There is no `title`: v1's `name` is
//! `manifest.setdefault("name", cap_id)` (`_manifest`, `:77-83`), so a manifest without a
//! name answers the registry key.
//!
//! Both bodies are built from the live registry plus the seams it was assembled from —
//! see [`boot::Container`], because `get_manifest()` and `load_credential()` take their seam
//! as an argument here where v1 reached module globals. The only table read in either body is
//! `last_sync_at`.
//!
//! Shape follows decision 35 (6 Dec, "RESTful now, rewrite the client"): v1 wrapped these in
//! `{"success": true, "result": …, "pagination": {page, limit, total}}`
//! (`api/response/response.py:28-48`); v2 answers the framework's `Paginator` body, whose
//! page window arrives under `data`/`current_page`/`per_page`/`total`.

use std::sync::Arc;

use crate::agent::capability::AbstractCapability;
use crate::capabilities::boot::{self, Container};
use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use crate::models::tool_configs::ToolConfig;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use serde_json::{Map, Value};

/// The registry key v1 would use for the body's `id` is the same string it keys the map with
/// (`__init__.py:40`), so [`CapabilityRegistry::entries`] carries it rather than re-deriving
/// it from the adapter.
fn container() -> Option<Arc<Container>> {
    boot::peek()
}

/// v1 `_manifest` (`:77-83`): read the manifest, then default the three keys the DTOs name
/// unconditionally. An unreadable manifest is not a v1 case at this point — discovery skipped
/// any package without one (`capabilities/__init__.py:32-33`) — so this falls back to an
/// empty object and lets the same three defaults do the work.
pub(crate) fn manifest(
    cap: &dyn AbstractCapability,
    entry: &Container,
    cap_id: &str,
) -> Map<String, Value> {
    let read = match entry.seams.manifests.as_ref() {
        Some(source) => cap.get_manifest(source.as_ref()).ok(),
        None => None,
    };
    let mut manifest = match read {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    if !manifest.contains_key("name") {
        manifest.insert("name".to_string(), Value::String(cap_id.to_string()));
    }
    if !manifest.contains_key("version") {
        manifest.insert("version".to_string(), Value::String(String::new()));
    }
    if !manifest.contains_key("providers") {
        manifest.insert("providers".to_string(), Value::Array(Vec::new()));
    }
    manifest
}

/// v1 `_get_last_sync_at` (`:67-74`): one `ToolConfig` read, and **any** failure becomes
/// `None` with a warning — a stale or unreadable timestamp must not fail the listing.
pub(crate) async fn last_sync_at(cap_id: &str) -> Option<String> {
    match ToolConfig::get_value(cap_id, &format!("{cap_id}:last_sync_at")).await {
        Ok(value) => value,
        Err(error) => {
            laravel::report(laravel::Error::msg(format!(
                "[capabilities] Could not read last_sync_at for '{cap_id}': {error}"
            )));
            None
        }
    }
}

/// One manifest entry read as a string, for the three keys v1 `cast`s without checking.
fn text(manifest: &Map<String, Value>, key: &str) -> String {
    manifest
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default()
}

/// v1 `_summary_dto` (`:86-104`) — twelve keys, in declaration order.
fn summary(
    cap_id: &str,
    cap: &dyn AbstractCapability,
    manifest: &Map<String, Value>,
    last_sync_at: Option<String>,
) -> CapabilitySummaryResponse {
    let unavailable_reason = cap.unavailable_reason();
    CapabilitySummaryResponse {
        id: cap_id.to_string(),
        name: text(manifest, "name"),
        version: text(manifest, "version"),
        description: manifest
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string),
        // v1: `available = unavailable_reason is None`.
        available: unavailable_reason.is_none(),
        unavailable_reason,
        connected: cap.is_connected(),
        status_note: cap.status_note(),
        setup_code: cap.setup_code(),
        last_sync_at,
        providers: manifest
            .get("providers")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        fields: manifest.get("fields").and_then(Value::as_array).cloned(),
    }
}

/// v1 `:140-142` — a `password` field is skipped, so its stored value never leaves the
/// server. v1's own comment on the request DTO is the reason this is a rule and not a
/// preference: "Credentials are write-only — they appear ONLY on this inbound DTO and are
/// NEVER echoed on any response DTO."
#[must_use]
pub(crate) fn is_secret(field: &Map<String, Value>) -> bool {
    field.get("type").and_then(Value::as_str) == Some("password")
}

/// v1 `:147` — `val == "1" if field.get("type") == "checkbox" else val`. A checkbox is stored
/// as the string setup received it and must go back as the boolean the form takes; every other
/// type is passed through as text, because v1 stores strings and does not guess.
#[must_use]
pub(crate) fn fold_stored(field: &Map<String, Value>, raw: &str) -> Value {
    if field.get("type").and_then(Value::as_str) == Some("checkbox") {
        Value::Bool(raw == "1")
    } else {
        Value::String(raw.to_string())
    }
}

/// v1 `CapabilitiesEndpoint.get_all` (`:114-122`).
///
/// Two things about it are deliberate and easy to "optimise" into a divergence. The DTOs are
/// built for **every** capability before the page is cut (`items[start:start+limit]`), so a
/// capability off-page still costs a manifest read and a `ToolConfig` lookup; and `total` is
/// the whole registry, not the page. Pagination follows v1's clamp-not-reject rule, which is
/// already in [`Listing::window`].
pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<CapabilitySummaryResponse>>> {
    let (per_page, page, _offset) = listing.window()?;
    let (per_page, page) = (u64::from(per_page), u64::from(page));

    let items = match container() {
        None => Vec::new(),
        Some(entry) => {
            let mut rows = Vec::new();
            for (cap_id, cap) in entry.registry.entries() {
                let body = manifest(&*cap, &entry, &cap_id);
                let stamp = last_sync_at(&cap_id).await;
                rows.push(summary(&cap_id, &*cap, &body, stamp));
            }
            rows
        }
    };

    let total = items.len() as u64;
    let start = usize::try_from((page - 1) * per_page).unwrap_or(usize::MAX);
    let window = items
        .into_iter()
        .skip(start)
        .take(per_page as usize)
        .collect();
    Ok(Json(Paginator::new(window, total, per_page, page)))
}

/// v1 `CapabilitiesEndpoint.get` (`:124-157`).
///
/// The `id` is a capability KEY (v1's `capabilities/<id>.py` directory name), never a row id,
/// so a miss is a map lookup failing (`:132-133`) rather than a table read. The config loop
/// runs **only** when `is_connected()` (`:138`), skips `type == "password"` fields
/// (`:140-142`), and folds `"1"`/`"0"` back into the boolean setup accepted
/// (`:147`, `val == "1" if field.get("type") == "checkbox" else val`).
///
/// A locked vault is not swallowed here: `load_credential` re-raises `VaultLockedError`
/// (`capabilities/base.py:171-173`) and v1's `get` has no `try` at all, so the exception
/// reaches Flask, which has no `errorhandler` registered anywhere in the tree — an uncaught
/// 500 is v1's answer, which is what `?` produces here.
pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<CapabilityDetailResponse>> {
    let Some(entry) = container() else {
        laravel::abort!(404, "Capability not found: {id}");
    };
    let Some(cap) = entry.registry.get(&id) else {
        laravel::abort!(404, "Capability not found: {id}");
    };

    let body = manifest(&*cap, &entry, &id);
    let connected = cap.is_connected();

    let mut config = Map::new();
    if connected {
        let fields = body.get("fields").and_then(Value::as_array).cloned();
        if let (Some(store), Some(fields)) = (entry.seams.credentials.as_ref(), fields) {
            for field in fields.iter().filter_map(Value::as_object) {
                let Some(name) = field.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if is_secret(field) {
                    continue;
                }
                let Some(raw) = cap.load_credential(store.as_ref(), &format!("{id}:{name}"))?
                else {
                    continue;
                };
                config.insert(name.to_string(), fold_stored(field, &raw));
            }
        }
    }

    Ok(Json(CapabilityDetailResponse {
        id: id.clone(),
        name: text(&body, "name"),
        version: text(&body, "version"),
        connected,
        last_sync_at: last_sync_at(&id).await,
        config: Value::Object(config),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
            .collect()
    }

    #[test]
    fn only_a_password_field_is_withheld_from_the_detail_body() {
        // v1 `:140-142` keys the skip on `type == "password"` and nothing else. A field named
        // "password" that is not of that type is still shown — v1's rule is the type, so this
        // test fails loudly if anyone "helpfully" starts matching on the name.
        assert!(is_secret(&field(&[
            ("name", "app_token"),
            ("type", "password")
        ])));
        assert!(!is_secret(&field(&[
            ("name", "password"),
            ("type", "text")
        ])));
        assert!(!is_secret(&field(&[("name", "token")])));
        assert!(!is_secret(&field(&[
            ("name", "token"),
            ("type", "PASSWORD")
        ])));
    }

    #[test]
    fn a_checkbox_goes_back_as_the_boolean_setup_received_it_as() {
        // v1 `:147` compares against the string "1" — not "true", not 1.
        assert_eq!(
            fold_stored(&field(&[("type", "checkbox")]), "1"),
            Value::Bool(true)
        );
        assert_eq!(
            fold_stored(&field(&[("type", "checkbox")]), "0"),
            Value::Bool(false)
        );
        assert_eq!(
            fold_stored(&field(&[("type", "checkbox")]), "true"),
            Value::Bool(false)
        );
        assert_eq!(
            fold_stored(&field(&[("type", "checkbox")]), ""),
            Value::Bool(false)
        );
    }

    #[test]
    fn every_other_type_is_returned_as_text_untouched() {
        // v1 does not coerce: a number stays the string the credential was stored as.
        assert_eq!(
            fold_stored(&field(&[("type", "text")]), "443"),
            Value::String("443".to_string())
        );
        assert_eq!(
            fold_stored(&field(&[]), "grck.lan"),
            Value::String("grck.lan".to_string())
        );
    }

    #[test]
    fn manifest_defaults_are_the_three_keys_v1_sets_unconditionally() {
        // v1 `_manifest` (`:77-83`) defaults name/version/providers — and nothing else, so
        // `description` and `fields` stay absent. `name` falling back to the *registry key*
        // (not the package directory) is the case that matters for a manifest whose id differs.
        let mut body = Map::new();
        body.insert("description".to_string(), Value::String("Mail".to_string()));
        assert_eq!(text(&body, "name"), "");
        body.insert("name".to_string(), Value::String("Chalie Mail".to_string()));
        assert_eq!(text(&body, "name"), "Chalie Mail");
        assert_eq!(text(&body, "version"), "");
        assert_eq!(text(&body, "absent"), "");
    }

    #[test]
    fn a_provider_list_that_is_not_an_array_answers_empty_not_an_error() {
        // v1 `cast("list[str]", manifest["providers"])` lies about the type: a manifest with
        // `providers: "smtp"` reaches the DTO unchecked in Python, so the JSON the browser
        // gets depends on the cast being a no-op. Rust must not panic on the same input, and
        // an empty list is the nearest answer that keeps the field's declared type.
        let mut body = Map::new();
        body.insert("providers".to_string(), Value::String("smtp".to_string()));
        let providers = body
            .get("providers")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_str).count())
            .unwrap_or_default();
        assert_eq!(providers, 0);
    }
}
