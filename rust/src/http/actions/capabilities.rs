use crate::dto::request::capabilities::CapabilitySetupRequest;
use crate::dto::response::capabilities::CapabilityStatusResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

/// All five capability routes resolve their subject through v1's
/// `_load_caps()` (`backend/api/endpoints/capabilities.py:55-63`), a lazy
/// `from capabilities import load_capabilities` — the live channel-adapter
/// registry, not a table. Nothing in this crate corresponds to it (`src/lib.rs`
/// exposes app, config, db, dto, http, models, routes, vault), and every verb also
/// needs the adapter itself: `disconnect()` drops credentials and closes the session,
/// `setup()` calls `configure()` — whose failure reasons are read off the outbound
/// HTTP error (`401/403` → `credentials_rejected`, certificate failure →
/// `certificate_untrusted`, else `unreachable`, `actions/capabilities/setup.py:59-66`)
/// — then `is_connected()`/`setup_pending()` and an initial `monitor()` sync on a
/// daemon thread (`:110-127`). Outbound HTTP is not available in this crate.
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
