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

pub async fn status(Query(_listing): Query<Listing>) -> NotBuilt<SystemStatus> {
    NotBuilt::new("GET /api/system/status")
}

pub async fn records(Query(_query): Query<RecordsQuery>) -> NotBuilt<RecordsPage> {
    NotBuilt::new("GET /api/system/observability/records")
}

pub async fn tools(Query(_listing): Query<Listing>) -> NotBuilt<ToolUsageList> {
    NotBuilt::new("GET /api/system/observability/tools")
}

pub async fn token_usage(Query(_query): Query<TokenUsageQuery>) -> NotBuilt<serde_json::Value> {
    NotBuilt::new("GET /api/system/observability/token-usage")
}

pub async fn world_state(Query(_listing): Query<Listing>) -> NotBuilt<serde_json::Value> {
    NotBuilt::new("GET /api/system/observability/world-state")
}

pub async fn write_queue(Query(_listing): Query<Listing>) -> NotBuilt<WriteQueueStats> {
    NotBuilt::new("GET /api/system/observability/write-queue")
}

pub async fn errors(Query(_listing): Query<Listing>) -> NotBuilt<ErrorsList> {
    NotBuilt::new("GET /api/system/observability/errors")
}

pub async fn setting_get(Params(_key): Params<String>) -> NotBuilt<Setting> {
    NotBuilt::new("GET /api/system/settings/{key}")
}

pub async fn setting_put(
    Params(_key): Params<String>,
    Valid(_body): Valid<SettingWrite>,
) -> NotBuilt<Setting> {
    NotBuilt::new("PUT /api/system/settings/{key}")
}

pub async fn network_get() -> NotBuilt<NetworkState> {
    NotBuilt::new("GET /api/system/network")
}

pub async fn network_put(Valid(_body): Valid<NetworkUpdate>) -> NotBuilt<NetworkUpdateResult> {
    NotBuilt::new("PUT /api/system/network")
}
