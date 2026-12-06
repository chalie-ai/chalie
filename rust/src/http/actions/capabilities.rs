//! `/api/capabilities/*` — v1 `CapabilitiesDisconnect`, `CapabilitiesSetup`,
//! `CapabilitiesStatus`.

use crate::dto::request::capabilities::CapabilitySetupRequest;
use crate::dto::response::capabilities::CapabilityStatusResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `POST /api/capabilities/disconnect/{id?}` — v1 `CapabilitiesDisconnect.post`;
/// `404 "Capability not found"`. `204`.
pub async fn disconnect(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/capabilities/disconnect")
}

/// `POST /api/capabilities/setup/{id?}` — v1 `CapabilitiesSetup.post`, body
/// `CapabilitySetupRequest`; `403` vault sealed, `404 "Capability not found"`,
/// `422` invalid configuration or a failed connection. `204`.
pub async fn setup(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<CapabilitySetupRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/capabilities/setup")
}

/// `GET /api/capabilities/status/{id?}` — v1 `CapabilitiesStatus.get`,
/// `CapabilityStatusResponse`.
pub async fn status(Params(_id): Params<Option<String>>) -> NotBuilt<CapabilityStatusResponse> {
    NotBuilt::new("GET /api/capabilities/status")
}
