use crate::dto::contract::network::{NetworkState, NetworkUpdate, NetworkUpdateResult};
use crate::dto::contract::observability_errors::ErrorsList;
use crate::dto::contract::observability_records::RecordsPage;
use crate::dto::contract::observability_tools::ToolUsageList;
use crate::dto::contract::setting::{Setting, SettingWrite};
use crate::dto::contract::system_status::SystemStatus;
use crate::dto::contract::write_queue::WriteQueueStats;
use crate::dto::query::listing::Listing;
use crate::dto::query::system::{RecordsQuery, TokenUsageQuery};
use laravel::prelude::*;

pub async fn status(Query(_listing): Query<Listing>) -> laravel::Result<Json<SystemStatus>> {
    laravel::abort!(501, "GET /api/system/status is not implemented");
}

pub async fn records(Query(_query): Query<RecordsQuery>) -> laravel::Result<Json<RecordsPage>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/records is not implemented"
    );
}

pub async fn tools(Query(_listing): Query<Listing>) -> laravel::Result<Json<ToolUsageList>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/tools is not implemented"
    );
}

pub async fn token_usage(
    Query(_query): Query<TokenUsageQuery>,
) -> laravel::Result<Json<serde_json::Value>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/token-usage is not implemented"
    );
}

pub async fn world_state(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<serde_json::Value>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/world-state is not implemented"
    );
}

pub async fn write_queue(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<WriteQueueStats>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/write-queue is not implemented"
    );
}

pub async fn errors(Query(_listing): Query<Listing>) -> laravel::Result<Json<ErrorsList>> {
    laravel::abort!(
        501,
        "GET /api/system/observability/errors is not implemented"
    );
}

pub async fn setting_get(Params(_key): Params<String>) -> laravel::Result<Json<Setting>> {
    laravel::abort!(501, "GET /api/system/settings/{{key}} is not implemented");
}

pub async fn setting_put(
    Params(_key): Params<String>,
    Valid(_body): Valid<SettingWrite>,
) -> laravel::Result<Json<Setting>> {
    laravel::abort!(501, "PUT /api/system/settings/{{key}} is not implemented");
}

pub async fn network_get() -> laravel::Result<Json<NetworkState>> {
    laravel::abort!(501, "GET /api/system/network is not implemented");
}

pub async fn network_put(
    Valid(_body): Valid<NetworkUpdate>,
) -> laravel::Result<Json<NetworkUpdateResult>> {
    laravel::abort!(501, "PUT /api/system/network is not implemented");
}
