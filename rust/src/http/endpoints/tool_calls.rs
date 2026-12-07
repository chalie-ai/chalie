use crate::dto::response::tool_calls::ToolCallDetail;
use laravel::prelude::*;

pub async fn show(Params(_id): Params<String>) -> laravel::Result<Json<ToolCallDetail>> {
    laravel::abort!(501, "GET /api/tool-calls/{{id}} is not implemented");
}
