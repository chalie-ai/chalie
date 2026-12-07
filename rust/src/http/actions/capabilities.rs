use crate::dto::request::capabilities::CapabilitySetupRequest;
use crate::dto::response::capabilities::CapabilityStatusResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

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
    laravel::abort!(501, "GET /api/capabilities/status is not implemented");
}
