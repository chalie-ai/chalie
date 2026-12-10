use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub status: String,
    pub version: String,
}

/// v1 `ClientTelemetry` (`api/dto/health.py:17-24`) — the `POST /health` heartbeat
/// body. v1 declares NO field and sets `extra="allow"`, so every key the client
/// sends survives deserialization and reaches `ClientContextService.save` as it
/// arrived.
///
/// The seven keys below are the ones v1 actually reads (`client_context_service.py`
/// pulls exactly `lat, lon, timezone, locale, language, currency, location`). They
/// are declared because this framework's input macro rejects `#[serde(flatten)]` —
/// there is no `extra="allow"` equivalent — so any other key is dropped here rather
/// than carried. Nothing in v2 reads such a key today; the one consumer v1 had is
/// its WorldState signal absorb (`api/system.py:66-85`, `device_class` and friends),
/// and WorldState signals are not ported. That is the divergence to close when they
/// are, and it is written here rather than left silent.
///
/// An empty Rust struct would have accepted the same bodies but dropped ALL seven,
/// which is the silent half of the feature: the timezone the whole D17 rule reads
/// arrives in this body.
#[derive(Debug, Clone, Serialize)]
#[laravel::input]
#[validate(anyone)]
pub struct ClientTelemetry {
    pub timezone: Option<String>,
    pub locale: Option<String>,
    pub language: Option<String>,
    pub currency: Option<String>,
    pub location: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}
