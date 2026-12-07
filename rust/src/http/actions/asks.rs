use crate::dto::query::listing::Listing;
use crate::dto::request::asks::AskReplyRequest;
use crate::dto::response::asks::OpenAskResponse;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn dismiss(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/asks/dismiss is not implemented");
}

pub async fn open(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Vec<OpenAskResponse>>> {
    laravel::abort!(501, "GET /api/asks/open is not implemented");
}

pub async fn reply(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<AskReplyRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/asks/reply is not implemented");
}
