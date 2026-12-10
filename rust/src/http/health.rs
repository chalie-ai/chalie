use crate::dto::contract::health::{ClientTelemetry, Health};
use crate::dto::contract::readiness::Readiness;
use crate::services::client_context::{ClientContext, ClientContextService};
use crate::services::locale::utc_now;
use laravel::db;
use laravel::http::StatusCode;
use laravel::prelude::*;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn alive() -> Health {
    Health {
        status: "ok".to_string(),
        version: VERSION.to_string(),
    }
}

pub async fn health() -> laravel::Result<Json<Health>> {
    Ok(Json(alive()))
}

/// v1 `POST /health` (`api/system.py:103-118`) — the heartbeat ingest. The body is
/// loose (see [`ClientTelemetry`]), it is saved best-effort, and the probe still
/// answers 200: a client that cannot report its context must not look unhealthy.
///
/// This is the ONLY writer of the locale snapshot. Without it every rendering in the
/// app stays on the UTC fallback, which is the half of D17 that makes the rest of it
/// observable.
///
/// Two faithful differences from v1, both seams rather than fictions:
/// - v1 logs a failure (`[HEALTH] Failed to save client context`, `api/system.py:116`).
///   This crate has no logger yet — the JSON-lines logger is an unported subsystem —
///   so the error is dropped, which is what v1's `except` looks like from outside.
/// - v1 also calls `_absorb_heartbeat_signals` (`api/system.py:66-85`), pushing
///   `device_class` and friends into its WorldState. WorldState signals are not
///   ported, so that call is not attempted here.
pub async fn health_post(Valid(body): Valid<ClientTelemetry>) -> laravel::Result<Json<Health>> {
    // One reader of the loose keys, not two: the DTO carries them, the lenient
    // reading (`float()` accepts a numeric string, an empty string is no value)
    // stays in `ClientContext::heartbeat_from_value`, which is probed against v1.
    let beat = ClientContext::heartbeat_from_value(&serde_json::to_value(&body)?);
    let _ = ClientContextService::shared()
        .save(&beat, utc_now(), None)
        .await;
    Ok(Json(alive()))
}

/// v1 `GET /ready` (`backend/api/system.py:152-175`) answers 200 only when EVERY
/// component of `services/preflight_service.run_preflight()` is `status == "ok"`,
/// and 503 otherwise — and it names them in the body: `sqlite`, `memory`,
/// `embeddings`, `onnx`.
///
/// This probe is SQLite-only on purpose. The other three components probe
/// subsystems that do not exist in this crate yet — there is no MemoryStore
/// connection, no embedding client and no ONNX runtime — so emitting them would be
/// five hardcoded `"ok"` rows on an unauthenticated endpoint, i.e. a lie. The
/// component half is a pass-9 gap, not a missing helper.
///
/// A failed probe must answer 503 with `{"ready": false}`, not a bare 500: the
/// whole point of the endpoint is that an unreachable database reads as "not ready".
pub async fn ready() -> laravel::Result<Response> {
    let ready = db::query!("SELECT 1 AS ok")
        .select_one()
        .await
        .is_ok_and(|row| row.is_some());

    let response = Json(Readiness { ready }).into_response();

    if ready {
        return Ok(response);
    }

    Ok(response.with_status(StatusCode::SERVICE_UNAVAILABLE))
}

pub async fn metrics(
    Query(_query): Query<crate::dto::query::listing::Listing>,
) -> laravel::Result<Response> {
    // Not DB-backed: v1's `MetricsService().get_dashboard_data()`
    // (`backend/api/system.py:179-192`, body `services/metrics_service.py:55-98`)
    // reads day-keyed counters and timing rollups out of the MemoryStore
    // (`metrics:counter:<name>:<date>`, `metrics:timing:<op>:<date>` — `store.get`,
    // `store.lrange`), plus one exact `Transcript` COUNT for `user_messages_total`.
    // This crate has no MemoryStore/connection layer at all, so 6 of the 8 counters
    // and all 3 timing averages have nowhere to be read from. The Transcript count
    // alone would be a fake dashboard.
    laravel::abort!(501, "GET /metrics is not implemented");
}
