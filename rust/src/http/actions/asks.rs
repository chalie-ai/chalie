use crate::dto::query::listing::Listing;
use crate::dto::request::asks::AskReplyRequest;
use crate::dto::response::asks::OpenAskResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn dismiss(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/asks/dismiss")
}

pub async fn open(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<OpenAskResponse>> {
    NotBuilt::new("GET /api/asks/open")
}

pub async fn reply(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<AskReplyRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/asks/reply")
}
