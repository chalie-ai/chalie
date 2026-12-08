use crate::dto::query::listing::Listing;
use crate::dto::request::asks::AskReplyRequest;
use crate::dto::response::asks::OpenAskResponse;
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;

/// The three ask routes all sit on one thing this crate does not have: v1's
/// `AskUser` registry (`backend/services/ask_user.py:176-276`) — a process-global
/// `dict[str, (OpenAsk, AskCallback)]` under a lock, NOT a table. It is written by
/// the agent runtime (permission asks, browser hand-offs, questions, sign-in codes),
/// and every open/close also broadcasts an `ask_opened`/`ask_closed` frame over the
/// websocket (`:253-261`, `266-275`); `reply` even runs the waiting caller's
/// callback. There is no ask store, no websocket/WsMessage layer and no runtime
/// caller in this crate (`src/lib.rs`: only app, config, db, dto, http, models,
/// routes, vault), so there is nothing for these handlers to list, cancel or answer.
pub async fn dismiss(Params(_id): Params<Option<String>>) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/asks/dismiss is not implemented");
}

pub async fn open(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<OpenAskResponse>>> {
    // v1 `AsksOpen.get` (`api/actions/asks/open.py:26-36`) answers
    // `AskUser.open_asks()` — every open ask, oldest first, as one page
    // (`page=1, limit=max(total,1), total`). Blocked on the same registry.
    laravel::abort!(501, "GET /api/asks/open is not implemented");
}

pub async fn reply(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<AskReplyRequest>,
) -> laravel::Result<NoContent> {
    // v1 `AsksReply.post` (`api/actions/asks/reply.py:26-45`): `AskUser.reply(id, value)`
    // — first reply wins, 404 when not open, and an `AskReplyInvalid` value is a 400
    // (`"A <kind> ask cannot take that value"`) that leaves the ask open. Blocked on
    // the same registry: validating a reply needs the ask's kind, which lives only there.
    laravel::abort!(501, "POST /api/asks/reply is not implemented");
}
