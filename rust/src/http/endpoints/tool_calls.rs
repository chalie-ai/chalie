//! `GET /api/tool-calls/{id}` — v1 tip `api/endpoints/tool_calls.py:34-46`, a thin
//! shell over `TurnSerializerService.tool_call()`
//! (`services/turn_serializer_service.py:344-360`): the row, plus the `delegate`
//! the call spawned, the `pages` a browsing call reached and the `card` its result
//! renders as. The read is the model's — `ToolCall::detail`
//! (`models/tool_calls.rs`) — which is also where a turn read's chips come from, so
//! both use one bounded delegate window and only THIS read touches `result`:
//! upstream 7c41a42b's other half, a turn read no longer reads a call's result, so
//! the full record is read only when its own row is opened.
//!
//! Three v1 behaviours are deliberately NOT reproduced and are noted rather than
//! hidden: `json.loads(call.params)` (`:348`) and the unreadable-envelope path of
//! `_browser_page` (`turn_serializer_service.py:154-165`) raise in Python and 500
//! the request, while here an unparseable `params` answers `null` and an
//! unreadable envelope answers no page, which is the intent the service logs ("no
//! page listed"); and `card` is always null, because the builder
//! (`services/rich_media_parser.py:51` and its skill-tag parser) is not ported.

use crate::dto::contract::chip::DelegateRef;
use crate::dto::response::tool_calls::{Page, ToolCallDetail};
use crate::http::rest;
use crate::models::tool_calls::{Detail, ToolCall, ToolCallRead};

use laravel::prelude::*;
use serde_json::Value;

/// v1 `BrowserAbility.NAME` and `WebBrowseAbility.NAME` — the only two tools that
/// ever carry pages (`turn_serializer_service.py:167-181`). Both names are
/// already constants of this crate (`http/endpoints/policies.rs:14,40`).
const BROWSER: &str = "browser";
const WEB_BROWSE: &str = "web_browse";

/// v1 `DispatchService._render`'s envelope header prefix for a browser call —
/// `[browser(status=…, url=…, title=…)]` (`services/dispatch_service.py:585-623`).
const ENVELOPE: &str = "[browser(";

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<ToolCallDetail>> {
    let Some(number) = id.parse::<i64>().ok() else {
        laravel::abort!(404, "Not found");
    };

    // The whole read is the model's: `ToolCall::detail`
    // (`models/tool_calls.rs`), whose CTE is `Transcript.delegate_turns`
    // (`models/transcript.py:225-242`) with its one-minute `_CHILD_ROW_LAG`
    // (`transcript.py:9`) and the `working`/end-state reads of `_delegates`
    // (`turn_serializer_service.py:141-152`) — the same window `ToolCall::chips`
    // uses, so an opened row and a turn's chips agree by construction. v1 skips the
    // lookup for anything that is not a watchable delegate ability
    // (`AbilityRegistry.is_watchable_delegate`); the channel test does it instead,
    // since only a delegate turn is ever stamped with `tool_call_id` on a
    // `delegate:%` channel. A call with no child row keeps every `fc` column NULL,
    // which is v1's "simply absent". This is the ONLY read of `tool_calls.result`
    // left on the HTTP read path.
    let Some(row) = ToolCall::detail(number).await? else {
        laravel::abort!(404, "Not found");
    };

    let delegate = match (&row.child, row.child_turn) {
        // v1 `_delegates` (`turn_serializer_service.py:141-152`) names the child by
        // its channel and its THREAD id — `DelegateRef.thread_id`
        // (`api/dto/chip.py`), the transcript `turn_id` the child turn belongs to.
        (Some(channel), Some(thread_id)) => Some(DelegateRef {
            channel: channel.clone(),
            thread_id,
            working: row.child_open.unwrap_or(0) > 0,
            crashed: row.child_state.as_deref() == Some("crashed"),
            cancelled: row.child_state.as_deref() == Some("cancelled"),
        }),
        _ => None,
    };

    let pages = pages(&row, delegate.as_ref()).await?;

    Ok(Json(ToolCallDetail {
        id: row.id,
        tool_name: row.tool_name.clone(),
        params: params(row.params.as_deref()),
        result: row.result.clone(),
        summary: row.summary.clone().unwrap_or_default(),
        state: row.state.clone(),
        created_at: rest::iso(row.created_at),
        ended_at: row.ended_at.map(rest::iso),
        // Not reproducible yet: v1 answers `card` from
        // `services/rich_media_parser.py:51`, a skill-tag parser over the stored
        // result (`turn_serializer_service.py:359`); that service is not ported, so
        // the key v1 added at 7c41a42b is on the wire as null.
        card: None,
        delegate,
        pages,
    }))
}

/// v1 `_pages` (`turn_serializer_service.py:167-181`): a `browser` call's own
/// page; for a `web_browse` call the page of every `browser` call its child turn
/// made — `ToolCall.by_turn` ordering, `models/tool_call.py:62-70` — with a page
/// repeated back to back listed once. Empty for every other tool, and for a
/// `web_browse` call whose child turn is not found.
async fn pages(row: &Detail, delegate: Option<&DelegateRef>) -> laravel::Result<Vec<Page>> {
    if row.tool_name == BROWSER {
        return Ok(page_of(row.params.as_deref(), row.result.as_deref())
            .into_iter()
            .collect());
    }

    if row.tool_name != WEB_BROWSE {
        return Ok(Vec::new());
    }

    let Some(DelegateRef {
        channel, thread_id, ..
    }) = delegate
    else {
        return Ok(Vec::new());
    };

    let children = ToolCall::by_turn(channel, *thread_id).await?;

    let mut pages: Vec<Page> = Vec::new();

    for child in children.iter().filter(|child| child.tool_name == BROWSER) {
        // v1 lists a page once only when it repeats BACK TO BACK — a page
        // visited again after another one is listed again.
        if let Some(page) = page_of(child.params.as_deref(), child.result.as_deref())
            && pages.last().filter(|last| last.url == page.url).is_none()
        {
            pages.push(page);
        }
    }

    Ok(pages)
}

/// v1 `_browser_page` (`turn_serializer_service.py:154-165`): a finished call names
/// its page in the stored result; a running one has no result, so its page is the
/// `url` it was opened with, when it was given one.
fn page_of(params: Option<&str>, result: Option<&str>) -> Option<Page> {
    match result.filter(|value| !value.is_empty()) {
        // An envelope that cannot be read is a call with no page listed — v1
        // logs it and moves on (`turn_serializer_service.py:160-165`).
        Some(stored) => envelope(stored),
        None => serde_json::from_str::<Value>(params?)
            .ok()
            .and_then(|body| body.get("url").and_then(Value::as_str).map(str::to_owned))
            .filter(|url| !url.is_empty())
            .map(|url| Page {
                url,
                title: String::new(),
            }),
    }
}

/// v1 `DispatchService.read_browser_page` (`services/dispatch_service.py:585-623`).
/// Every `ValueError` it raises is a no-page answer to the caller, so each is an
/// `Option::None` here.
fn envelope(result: &str) -> Option<Page> {
    let (header, rest) = match result.split_once('\n') {
        Some((head, tail)) => (head, tail),
        None => (result, ""),
    };

    if !header.starts_with(ENVELOPE) || !header.ends_with(")]") {
        return None;
    }

    let meta = &header[ENVELOPE.len()..header.len() - 2];

    let (url, title) = if meta.starts_with("status=success") {
        let body: Value = serde_json::from_str(rest.split('\n').next()?).ok()?;
        let page = body.get("page")?.as_object()?;
        let url = match page.get("url") {
            Some(Value::String(value)) => Some(value.clone()),
            _ => None,
        };
        (
            url,
            match page.get("title") {
                Some(Value::String(value)) => value.clone(),
                _ => String::new(),
            },
        )
    } else if meta.starts_with("status=error") {
        // "a url never holds a space, and the title is always the header's last
        // field" — so the title is everything after the first `, title=`.
        let (fields, title) = match meta.split_once(", title=") {
            Some((head, tail)) => (head, tail.to_owned()),
            None => (meta, String::new()),
        };
        // v1 rebuilds the header meta as a dict, so a repeated key wins.
        let mut url: Option<String> = None;
        for field in fields.split(", ") {
            let (key, value) = match field.split_once('=') {
                Some((key, value)) => (key, value),
                None => (field, ""),
            };
            if key == "url" {
                url = Some(value.to_owned());
            }
        }
        (url, title)
    } else {
        return None;
    };

    let url = url.filter(|value| !value.is_empty())?;

    Some(Page { url, title })
}

/// v1 `json.loads(call.params)`; an unreadable payload answers `null` here where
/// v1 lets it 500.
fn params(raw: Option<&str>) -> Value {
    raw.and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or(Value::Null)
}
