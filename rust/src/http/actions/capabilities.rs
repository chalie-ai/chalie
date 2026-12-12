use crate::dto::request::capabilities::CapabilitySetupRequest;
use crate::dto::response::capabilities::CapabilityStatusResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

/// All five capability routes resolve their subject through v1's
/// `_load_caps()` (`backend/api/endpoints/capabilities.py:55-63`), a lazy
/// `from capabilities import load_capabilities` — the live channel-adapter
/// registry, not a table — here `crate::capabilities::boot::registry()`. Every verb also
/// needs the adapter itself: `disconnect()` drops credentials and closes the session,
/// `setup()` calls `configure()` — whose failure reasons are read off the outbound
/// HTTP error (`401/403` → `credentials_rejected`, certificate failure →
/// `certificate_untrusted`, else `unreachable`, `actions/capabilities/setup.py:59-66`)
/// — then `is_connected()`/`setup_pending()` and an initial `monitor()` sync on a
/// daemon thread (`:110-127`).
///
/// Outbound HTTP is available now (`services/http.rs` implements `HttpFetch`), so the stale
/// excuse that used to close this comment is gone. What still keeps these three at `501` is
/// the credential seam: `setup()` cannot store anything without a production
/// `CredentialStore`, and without it `wired_packages()` emits no package, so there is no
/// adapter to call. The `configure()` failure ladder it must reproduce (`:59-66`) reads
/// `401`/`403` → `credentials_rejected`, a certificate failure → `certificate_untrusted`,
/// else `unreachable` — which is the exact classification `services/http.rs` already does.
pub async fn disconnect(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/capabilities/disconnect is not implemented");
}

pub async fn setup(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<CapabilitySetupRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/capabilities/setup is not implemented");
}

pub async fn status(
    Params(_id): Params<Option<String>>,
) -> laravel::Result<Json<CapabilityStatusResponse>> {
    // v1 `CapabilitiesStatus.get` (`actions/capabilities/status.py:37-56`) answers
    // `unavailable_reason()`, `is_connected()`, `setup_pending()`, `status_note()`,
    // `setup_code()` off the adapter — the DB-only part of the body is
    // `_get_last_sync_at(cap_id)` alone.
    laravel::abort!(501, "GET /api/capabilities/status is not implemented");
}
