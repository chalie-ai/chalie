//! `/api/asks/*` — v1 `AsksDismiss`, `AsksOpen`, `AsksReply`.
//!
//! All three are cookie-only. Every handler is enveloped `204 No Content` except
//! `open`, which lists `OpenAskResponse`.

use crate::dto::query::listing::Listing;
use crate::dto::request::asks::AskReplyRequest;
use crate::dto::response::asks::OpenAskResponse;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `POST /api/asks/dismiss/{id?}` — v1 `AsksDismiss.post`; `404 "No open ask"`.
pub async fn dismiss(Params(_id): Params<Option<String>>) -> NotBuilt<()> {
    NotBuilt::new("POST /api/asks/dismiss")
}

/// `GET /api/asks/open/{id?}` — v1 `AsksOpen.get`, listing of
/// `OpenAskResponse`; empty rather than 404.
pub async fn open(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> NotBuilt<Vec<OpenAskResponse>> {
    NotBuilt::new("GET /api/asks/open")
}

/// `POST /api/asks/reply/{id?}` — v1 `AsksReply.post`, body `AskReplyRequest`
/// (`{"value": null | bool | {labels, other} | {code}}`); `404 "No open ask"`.
pub async fn reply(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<AskReplyRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/asks/reply")
}
