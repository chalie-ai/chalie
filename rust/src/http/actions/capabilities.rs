use crate::dto::request::capabilities::CapabilitySetupRequest;
use crate::dto::response::capabilities::CapabilityStatusResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn disconnect(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/capabilities/disconnect")
}

pub async fn setup(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<CapabilitySetupRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/capabilities/setup")
}

pub async fn status(Params(_id): Params<Option<String>>) -> NotBuilt<CapabilityStatusResponse> {
    NotBuilt::new("GET /api/capabilities/status")
}
