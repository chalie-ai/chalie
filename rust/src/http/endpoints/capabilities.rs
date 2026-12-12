use crate::dto::query::listing::Listing;
use crate::dto::response::capabilities::{CapabilityDetailResponse, CapabilitySummaryResponse};
use laravel::pagination::Paginator;
use laravel::prelude::*;

/// Both routes enumerate the live capability registry — v1's `_load_caps()`
/// (`backend/api/endpoints/capabilities.py:55-63`, a lazy
/// `from capabilities import load_capabilities`), which is
/// [`crate::capabilities::boot::registry`] here.
///
/// The bodies are built from eleven adapter methods, and v1 itself only ever calls those
/// eleven (`_Capability`, `:35-46`): `get_manifest`, `is_connected`, `unavailable_reason`,
/// `status_note`, `setup_pending`, `setup_code`, `load_credential`, `configure`, `connect`,
/// `disconnect`, `monitor`. Every one is a default on `AbstractCapability`, so the trait
/// object is sufficient — no adapter layer is missing. There is no `title`: v1's `name` is
/// `manifest.setdefault("name", cap_id)` (`_manifest`, `:77-83`), so a manifest without a
/// name answers the capability key.
///
/// The only table-backed field in either body is `last_sync_at`, from
/// `_get_last_sync_at` (`:67-74`) → `ToolConfig::get_value(cap_id, "{cap_id}:last_sync_at")`,
/// which swallows any read error into `None`.
///
/// These answer `501` because no package can register yet — `CredentialStore` and the four
/// per-package transport seams have no production implementor, so the registry is empty. An
/// empty `Paginator` today would be a lie, not a page.
pub async fn all(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<CapabilitySummaryResponse>>> {
    laravel::abort!(501, "GET /api/capabilities/all is not implemented");
}

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<CapabilityDetailResponse>> {
    // Same registry: the id is a capability KEY (v1's `capabilities/<id>.py` directory
    // name), not a row id, so v1's `NotFoundError(f"Capability not found: {cap_id}")`
    // (`:132-133`) misses a map entry, never a table. Note `show`'s config loop runs only
    // when `is_connected()` (`:138`), skips `type == "password"` fields (`:140-142`), and
    // folds `"1"`/`"0"` back into booleans for `type == "checkbox"` (`:147`).
    laravel::abort!(501, "GET /api/capabilities/{{id}} is not implemented");
}
