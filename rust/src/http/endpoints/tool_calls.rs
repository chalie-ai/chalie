use crate::dto::response::tool_calls::ToolCallDetail;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn show(Params(_id): Params<String>) -> NotBuilt<ToolCallDetail> {
    NotBuilt::new("GET /api/tool-calls/{id}")
}
