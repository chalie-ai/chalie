//! `/api/system/*` — v1 `backend/api/system.py`, 9 routes on `system_ns`
//! (`path="/api/system"`) plus the 3 on `health_ns` (`path="/"`, in `health.rs`).
//!
//! Every one of them is `@require_session`, and every success is
//! `200` — including `/status`, which is `200` for both `ok` and `degraded`.

use crate::dto::contract::network::{NetworkState, NetworkUpdate, NetworkUpdateResult};
use crate::dto::contract::observability_errors::ErrorsList;
use crate::dto::contract::observability_records::RecordsPage;
use crate::dto::contract::observability_tools::ToolUsageList;
use crate::dto::contract::setting::{Setting, SettingWrite};
use crate::dto::contract::system_status::SystemStatus;
use crate::dto::contract::write_queue::WriteQueueStats;
use crate::dto::query::listing::Listing;
use crate::dto::query::system::{RecordsQuery, TokenUsageQuery};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/system/status` — v1 `SystemStatusResource.get`, `SystemStatus`.
pub async fn status(Query(_listing): Query<Listing>) -> NotBuilt<SystemStatus> {
    NotBuilt::new("GET /api/system/status")
}

/// `GET /api/system/observability/records` — v1
/// `ObservabilityRecordsResource.get`, `RecordsPage`. `?source=graph|map` is
/// required (`400 "invalid source"`), `?offset>=0`, `?q` truncated to 200.
pub async fn records(Query(_query): Query<RecordsQuery>) -> NotBuilt<RecordsPage> {
    NotBuilt::new("GET /api/system/observability/records")
}

/// `GET /api/system/observability/tools` — v1
/// `ObservabilityToolsResource.get`, `ToolUsageList`.
pub async fn tools(Query(_listing): Query<Listing>) -> NotBuilt<ToolUsageList> {
    NotBuilt::new("GET /api/system/observability/tools")
}

/// `GET /api/system/observability/token-usage` — v1
/// `ObservabilityTokenUsageResource.get`. v1 declares no DTO: the body is an
/// opaque service-owned passthrough, so the `result` type is `Value`.
/// `422 "Invalid window …"`.
pub async fn token_usage(Query(_query): Query<TokenUsageQuery>) -> NotBuilt<serde_json::Value> {
    NotBuilt::new("GET /api/system/observability/token-usage")
}

/// `GET /api/system/observability/world-state` — v1
/// `ObservabilityWorldStateResource.get`, also an opaque passthrough.
pub async fn world_state(Query(_listing): Query<Listing>) -> NotBuilt<serde_json::Value> {
    NotBuilt::new("GET /api/system/observability/world-state")
}

/// `GET /api/system/observability/write-queue` — v1
/// `ObservabilityWriteQueueResource.get`, `WriteQueueStats`.
pub async fn write_queue(Query(_listing): Query<Listing>) -> NotBuilt<WriteQueueStats> {
    NotBuilt::new("GET /api/system/observability/write-queue")
}

/// `GET /api/system/observability/errors` — v1 `ObservabilityErrorsResource.get`,
/// `ErrorsList`.
pub async fn errors(Query(_listing): Query<Listing>) -> NotBuilt<ErrorsList> {
    NotBuilt::new("GET /api/system/observability/errors")
}

/// `GET /api/system/settings/{key}` — v1 `SettingsResource.get`, `Setting`.
pub async fn setting_get(Params(_key): Params<String>) -> NotBuilt<Setting> {
    NotBuilt::new("GET /api/system/settings/{key}")
}

/// `PUT /api/system/settings/{key}` — v1 `SettingsResource.put`, body
/// `SettingWrite`, `Setting` (`value` null after a delete). v1 answers 200 for a
/// write and for a delete alike.
pub async fn setting_put(
    Params(_key): Params<String>,
    Valid(_body): Valid<SettingWrite>,
) -> NotBuilt<Setting> {
    NotBuilt::new("PUT /api/system/settings/{key}")
}

/// `GET /api/system/network` — v1 `NetworkResource.get`, `NetworkState`.
pub async fn network_get() -> NotBuilt<NetworkState> {
    NotBuilt::new("GET /api/system/network")
}

/// `PUT /api/system/network` — v1 `NetworkResource.put`, `NetworkUpdateResult`.
///
/// v1 validates this body from a FORM, not JSON (`@expects(NetworkUpdate,
/// source="form")`, `system.py:575`), so the `Valid<NetworkUpdate>` extractor
/// reads `application/x-www-form-urlencoded` — the one place in the surface that
/// is not a JSON client. `422` for an invalid certificate/key or SSL with no
/// certificate.
pub async fn network_put(Valid(_body): Valid<NetworkUpdate>) -> NotBuilt<NetworkUpdateResult> {
    NotBuilt::new("PUT /api/system/network")
}
