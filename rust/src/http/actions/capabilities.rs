//! The three verbs all resolve their subject through v1's `_load_caps()`
//! (`backend/api/endpoints/capabilities.py:55-63`) — the live channel-adapter registry, not a
//! table — which is [`boot::peek`] here, together with the seams that built it
//! ([`boot::Container`]).
//!
//! v1 returns failure bodies as `{"success": false, "result": [], "error": message, "reason":
//! code}` (`api/response/response.py:51-61`). Decision 35 (6 Dec, "RESTful now, rewrite the
//! client") drops the wrapper but keeps the status, so v2 answers the same facts flat:
//! `{"message": …}` plus `{"reason": …}` where v1 named one. `reason` is not decoration —
//! `setup.py:44-52` calls it a plain code "which a client words for itself", so dropping it
//! would move English text into UI logic.

use std::sync::Arc;
use std::thread;

use crate::capabilities::boot::{self, Container};
use crate::dto::response::capabilities::CapabilityStatusResponse;
use crate::http::endpoints::capabilities::{last_sync_at, manifest};
use laravel::http::{NoContent, StatusCode};
use laravel::prelude::*;
use serde_json::{Map, Value};

/// v1 `setup.py:42`, the 403 body.
const ERR_VAULT: &str = "Vault is locked — please log out and log back in";
/// v1 `setup.py:43`, the body when `configure()` succeeded but nothing connected.
const ERR_CONNECTION: &str = "Connection failed — check credentials and try again";

fn failure(message: &str, reason: Option<&str>) -> Value {
    let mut body = Map::new();
    body.insert("message".to_string(), Value::String(message.to_string()));
    if let Some(reason) = reason {
        body.insert("reason".to_string(), Value::String(reason.to_string()));
    }
    Value::Object(body)
}

/// v1 passes `configure()` the body as `model_dump(exclude_none=True)`
/// (`setup.py:104`). `CapabilitySetupRequest` declares no fields (`api/request/capabilities.py:19-26`),
/// so that dump is exactly the set of *unknown* keys the client sent — and `exclude_none`
/// means a JSON `null` never reaches a package as a key it would then have to refuse. Reading
/// the body into a `Map` matches the first half; this matches the second.
#[must_use]
pub(crate) fn credentials(body: Map<String, Value>) -> Map<String, Value> {
    body.into_iter()
        .filter(|(_, value)| !value.is_null())
        .collect()
}

fn entry() -> Option<Arc<Container>> {
    boot::peek()
}

/// v1 `CapabilitiesDisconnect.post` (`disconnect.py:33-44`): look up, call, answer `204` with
/// no body. `disconnect()` is the package's own — it drops its credentials and closes its
/// session (`agent/capability.rs:352`) — so the route carries no credential logic of its own.
pub async fn disconnect(Params(id): Params<Option<String>>) -> laravel::Result<NoContent> {
    // v1's three verbs all declare `id` as a required path segment, so a missing id cannot
    // reproduce v1's message; the 404 is the same one with nothing to name.
    let Some(id) = id else {
        laravel::abort!(404, "Capability not found");
    };
    let Some(container) = entry() else {
        // v1 `NotFoundError(f"Capability not found: {cap_id}")` — same text, same 404, in all
        // three verbs (`disconnect.py:39-40`, `setup.py:94-95`, `status.py:41-42`).
        laravel::abort!(404, "Capability not found: {id}");
    };
    let Some(cap) = container.registry.get(&id) else {
        laravel::abort!(404, "Capability not found: {id}");
    };
    cap.disconnect();
    Ok(NoContent)
}

/// v1 `CapabilitiesSetup.post` (`setup.py:85-130`).
///
/// The body is an open credential bag. v1 declares `CapabilitySetupRequest` with **no**
/// fields and `extra="allow"` (`api/request/capabilities.py:19-26` — the one DTO in the tree
/// that relaxes the foundation's `extra="forbid"`), then hands configure()
/// `model_dump(exclude_none=True)`. A `Map` read the same way matches both halves: unknown
/// keys pass through untouched, and a JSON `null` is dropped rather than reaching a package as
/// a key it must then refuse. Credentials appear only here — no response body in this file
/// echoes them.
///
/// `configure()`'s failure ladder is v1's `_failure_reason` (`:59-67`), which reads the *type*
/// of the exception that escaped. Rust has no exception chain to walk out of a trait method,
/// so a package names a `SetupReason` on the error when it recognises the cause and the route
/// falls through to `invalid_configuration` when it does not — which is v1's own final `return`.
/// A vault failure is the one case that must not become a 422: v1's `VaultLockedError` is a
/// `ChalieException`, not a `ValueError` (`exceptions/exception.py:159`), so it skips the
/// inner `except ValueError` and the outer handler answers 403.
///
/// On success the response is `204` **before** the first sync finishes: v1 starts a daemon
/// thread running `cap.monitor()` (`:122-130`) and returns. A plain OS thread is the faithful
/// equivalent here — a Rust process exit abandons running threads exactly as a Python
/// interpreter exit abandons daemon ones, and the capability's own I/O goes through the
/// blocking bridge in `services::bridge`.
pub async fn setup(
    Params(id): Params<Option<String>>,
    Json(body): Json<Map<String, Value>>,
) -> laravel::Result<Response> {
    // v1's three verbs all declare `id` as a required path segment, so a missing id cannot
    // reproduce v1's message; the 404 is the same one with nothing to name.
    let Some(id) = id else {
        laravel::abort!(404, "Capability not found");
    };
    let Some(container) = entry() else {
        // v1 `NotFoundError(f"Capability not found: {cap_id}")` — same text, same 404, in all
        // three verbs (`disconnect.py:39-40`, `setup.py:94-95`, `status.py:41-42`).
        laravel::abort!(404, "Capability not found: {id}");
    };
    let Some(cap) = container.registry.get(&id) else {
        laravel::abort!(404, "Capability not found: {id}");
    };

    // v1 `:97-101` — a capability unavailable where Chalie runs is refused before anything
    // is written, and the message IS the reason string, with no `reason` key.
    if let Some(unavailable) = cap.unavailable_reason() {
        laravel::report(laravel::Error::msg(format!(
            "[capabilities] setup '{id}' refused: {unavailable}"
        )));
        return Ok(Json(failure(&unavailable, None))
            .into_response()
            .with_status(StatusCode::UNPROCESSABLE_ENTITY));
    }

    let credentials = credentials(body);

    if let Err(error) = cap.configure(&credentials) {
        laravel::report(laravel::Error::msg(format!(
            "[capabilities] setup '{id}' configure failed: {error}"
        )));
        // v1's outer `except VaultLockedError` (`:118-121`) beats its inner ValueError arm.
        if error.vault_locked {
            return Ok(Json(failure(ERR_VAULT, None))
                .into_response()
                .with_status(StatusCode::FORBIDDEN));
        }
        let reason = error
            .reason
            .unwrap_or(crate::agent::capability::SetupReason::InvalidConfiguration);
        return Ok(Json(failure(
            "Invalid capability configuration",
            Some(reason.as_str()),
        ))
        .into_response()
        .with_status(StatusCode::UNPROCESSABLE_ENTITY));
    }

    // v1 `:114-115` — configured but neither connected nor waiting on a code is a failure.
    if !cap.is_connected() && !cap.setup_pending() {
        return Ok(Json(failure(ERR_CONNECTION, None))
            .into_response()
            .with_status(StatusCode::UNPROCESSABLE_ENTITY));
    }

    // v1 `:122-131`. The thread keeps the adapter alive for as long as it runs, and a failed
    // first sync is logged, never surfaced — the caller already has its 204.
    let capability = Arc::clone(&cap);
    let name = format!("cap-init-{id}");
    let thread_id = id.clone();
    if thread::Builder::new()
        .name(name)
        .spawn(move || {
            capability.monitor();
            laravel::report(laravel::Error::msg(format!(
                "[capabilities] initial sync complete for '{thread_id}'"
            )));
        })
        .is_err()
    {
        // v1 has no equivalent failure: `threading.Thread.start()` only raises on a dead
        // interpreter. Nothing was promised to the caller beyond the sync attempt, so the 204
        // stands and the refusal is reported.
        laravel::report(laravel::Error::msg(format!(
            "[capabilities] initial sync could not start for '{id}'"
        )));
    }

    // v1 returns the empty string with 204 (`setup.py:130`), i.e. no body at all.
    Ok(NoContent.into_response())
}

/// v1 `CapabilitiesStatus.get` (`status.py:34-56`): the connectivity slice of the summary,
/// eight keys, and the only DB read in the body is `last_sync_at`.
pub async fn status(
    Params(id): Params<Option<String>>,
) -> laravel::Result<Json<CapabilityStatusResponse>> {
    // v1's three verbs all declare `id` as a required path segment, so a missing id cannot
    // reproduce v1's message; the 404 is the same one with nothing to name.
    let Some(id) = id else {
        laravel::abort!(404, "Capability not found");
    };
    let Some(container) = entry() else {
        // v1 `NotFoundError(f"Capability not found: {cap_id}")` — same text, same 404, in all
        // three verbs (`disconnect.py:39-40`, `setup.py:94-95`, `status.py:41-42`).
        laravel::abort!(404, "Capability not found: {id}");
    };
    let Some(cap) = container.registry.get(&id) else {
        laravel::abort!(404, "Capability not found: {id}");
    };

    let unavailable = cap.unavailable_reason();
    // v1 names `manifest` but never reads it here; the call is kept because it is what warms
    // the adapter's manifest cache on the route's first touch (`base.py` get_manifest).
    let _ = manifest(&*cap, &container, &id);

    Ok(Json(CapabilityStatusResponse {
        id: id.clone(),
        available: unavailable.is_none(),
        unavailable_reason: unavailable,
        connected: cap.is_connected(),
        pending: cap.setup_pending(),
        status_note: cap.status_note(),
        setup_code: cap.setup_code(),
        last_sync_at: last_sync_at(&id).await,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::capability::SetupReason;
    use serde_json::json;

    fn body(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn a_null_credential_is_dropped_the_way_exclude_none_drops_it() {
        // v1 `setup.py:104` `model_dump(exclude_none=True)`. A client that blanks a field and
        // sends `null` must not hand the package a key whose value is null — that is the
        // difference between "unset this" and "set this to nothing".
        let given = body(&[
            ("email", json!("dylan@example.com")),
            ("app_password", Value::Null),
            ("imap_host", json!("imap.fastmail.com")),
        ]);
        let passed = credentials(given);
        assert_eq!(passed.len(), 2);
        assert!(!passed.contains_key("app_password"));
        assert_eq!(passed["email"], json!("dylan@example.com"));
    }

    #[test]
    fn an_empty_body_is_an_empty_credential_bag_not_a_missing_one() {
        // v1 with `{}` gets `{}` and calls configure() anyway; the package then reports the
        // missing keys as a 422. Dropping the call here would move that decision into the
        // route, where v1 has no such branch.
        assert!(credentials(Map::new()).is_empty());
    }

    #[test]
    fn non_string_credential_types_survive_because_v1_never_narrows_them() {
        // The open DTO is `extra="allow"`: a port that arrives as a number, or a field list as
        // an array, passes straight through to `configure()` in v1.
        let given = body(&[
            ("port", json!(993)),
            ("tags", json!(["a"])),
            ("on", json!(true)),
        ]);
        let passed = credentials(given);
        assert_eq!(passed.len(), 3);
        assert_eq!(passed["port"], json!(993));
    }

    #[test]
    fn the_failure_body_carries_reason_only_when_v1_would() {
        // v1 `response.py:51-61` adds the key only `if reason is not None`, so an unconditional
        // `"reason": null` is a body shape the shipped client never sees.
        let plain = failure("Connection failed — check credentials and try again", None);
        assert_eq!(
            plain["message"],
            json!("Connection failed — check credentials and try again")
        );
        assert!(plain.get("reason").is_none());

        let coded = failure(
            "Invalid capability configuration",
            Some("credentials_rejected"),
        );
        assert_eq!(coded["message"], json!("Invalid capability configuration"));
        assert_eq!(coded["reason"], json!("credentials_rejected"));
    }

    #[test]
    fn the_four_reason_words_are_v1s_literals_exactly() {
        // v1 `setup.py:44-52` declares them as a `Literal[...]`, and the frontend words each one
        // itself. A rename here is a silent contract break, not a refactor.
        assert_eq!(
            SetupReason::CredentialsRejected.as_str(),
            "credentials_rejected"
        );
        assert_eq!(
            SetupReason::CertificateUntrusted.as_str(),
            "certificate_untrusted"
        );
        assert_eq!(SetupReason::Unreachable.as_str(), "unreachable");
        assert_eq!(
            SetupReason::InvalidConfiguration.as_str(),
            "invalid_configuration"
        );
    }
}
