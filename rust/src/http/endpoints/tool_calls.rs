//! `GET /api/tool-calls/{id}` — v1 `api/endpoints/tool_calls.py:44-50`, which is a
//! thin shell over `TurnSerializerService.tool_call()`
//! (`services/turn_serializer_service.py:538-560`): the row, plus the `delegate`
//! the call spawned and the `pages` a browsing call reached. The delegate lookup
//! is the same bounded window `http/turns.rs` already uses for the chips, so the
//! per-call read and the chips agree by construction; only the tool's own row is
//! addressed here.
//!
//! Two v1 behaviours are deliberately NOT reproduced and are noted rather than
//! hidden: `json.loads(call.params)` (`:546`) and the unreadable-envelope path of
//! `_browser_page` (`:262-266`) raise in Python and 500 the request, while here an
//! unparseable `params` answers `null` and an unreadable envelope answers no page,
//! which is the intent the service logs ("no page listed").

use crate::dto::contract::chip::DelegateRef;
use crate::dto::response::tool_calls::{Page, ToolCallDetail};
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

/// v1 `BrowserAbility.NAME` and `WebBrowseAbility.NAME` — the only two tools that
/// ever carry pages (`turn_serializer_service.py:267-285`). Both names are
/// already constants of this crate (`http/endpoints/policies.rs:14,40`).
const BROWSER: &str = "browser";
const WEB_BROWSE: &str = "web_browse";

/// v1 `DispatchService._render`'s envelope header prefix for a browser call —
/// `[browser(status=…, url=…, title=…)]` (`services/dispatch_service.py:585-623`).
const ENVELOPE: &str = "[browser(";

#[derive(FromRow)]
struct Row {
    id: i64,
    tool_name: String,
    params: Option<String>,
    result: Option<String>,
    summary: Option<String>,
    state: String,
    created_at: Timestamp,
    ended_at: Option<Timestamp>,
    child: Option<String>,
    child_turn: Option<i64>,
    child_state: Option<String>,
    child_open: Option<i64>,
}

#[derive(FromRow)]
struct Child {
    tool_name: String,
    params: Option<String>,
    result: Option<String>,
}

pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<ToolCallDetail>> {
    let Some(number) = id.parse::<i64>().ok() else {
        laravel::abort!(404, "Not found");
    };

    // The CTE is `Transcript.delegate_turns` (`models/transcript.py:338-348`)
    // including its one-minute `_CHILD_ROW_LAG` (`transcript.py:28`), and the two
    // execution subqueries are the `working` and end-state reads of `_delegates`
    // (`turn_serializer_service.py:238-245`); the shape is the same one
    // `http/turns.rs::project` now uses. v1 skips the lookup for anything that is
    // not a watchable delegate ability (`AbilityRegistry.is_watchable_delegate`);
    // the channel test does it instead, since only a delegate turn is ever
    // stamped with `tool_call_id` on a `delegate:%` channel. A call with no child
    // row keeps every `fc` column NULL, which is v1's "simply absent".
    let found = db::query!(
        "WITH first_child AS (
            SELECT tc.id AS call_id, tr.channel AS child, tr.turn_id AS child_turn
            FROM tool_calls tc
            JOIN transcript tr ON tr.id = (
                SELECT t2.id FROM transcript t2
                WHERE t2.tool_call_id = CAST(tc.id AS TEXT)
                    AND t2.channel LIKE 'delegate:%'
                    AND t2.created_at >= tc.created_at
                    AND (tc.ended_at IS NULL
                        OR t2.created_at <= datetime(tc.ended_at, '+1 minute'))
                ORDER BY t2.id ASC LIMIT 1)
         )
         SELECT tc.id AS id, tc.tool_name AS tool_name, tc.params AS params,
            tc.result AS result, tc.summary AS summary, tc.state AS state,
            tc.created_at AS created_at, tc.ended_at AS ended_at,
            fc.child AS child, fc.child_turn AS child_turn,
            (SELECT te.state FROM turn_executions te WHERE te.channel = fc.child
                AND te.turn_id = fc.child_turn ORDER BY te.id DESC LIMIT 1) AS child_state,
            (SELECT COUNT(*) FROM turn_executions te WHERE te.channel = fc.child
                AND te.turn_id = fc.child_turn AND te.ended_at IS NULL) AS child_open
         FROM tool_calls tc
         LEFT JOIN first_child fc ON fc.call_id = tc.id
         WHERE tc.id = {number}"
    )
    .select_one_as::<Row>()
    .await?;

    let Some(row) = found.as_ref() else {
        laravel::abort!(404, "Not found");
    };

    let delegate = match (&row.child, row.child_turn) {
        (Some(channel), Some(turn_id)) => Some(DelegateRef {
            channel: channel.clone(),
            turn_id,
            working: row.child_open.unwrap_or(0) > 0,
            crashed: row.child_state.as_deref() == Some("crashed"),
            cancelled: row.child_state.as_deref() == Some("cancelled"),
        }),
        _ => None,
    };

    let pages = pages(row, delegate.as_ref()).await?;

    Ok(Json(ToolCallDetail {
        id: row.id,
        tool_name: row.tool_name.clone(),
        params: params(row.params.as_deref()),
        result: row.result.clone(),
        summary: row.summary.clone().unwrap_or_default(),
        state: row.state.clone(),
        created_at: rest::iso(row.created_at),
        ended_at: row.ended_at.map(rest::iso),
        delegate,
        pages,
    }))
}

/// v1 `_pages` (`turn_serializer_service.py:267-285`): a `browser` call's own
/// page; for a `web_browse` call the page of every `browser` call its child turn
/// made — `ToolCall.by_turn` ordering, `models/tool_call.py:101-113` — with a page
/// repeated back to back listed once. Empty for every other tool, and for a
/// `web_browse` call whose child turn is not found.
async fn pages(row: &Row, delegate: Option<&DelegateRef>) -> laravel::Result<Vec<Page>> {
    if row.tool_name == BROWSER {
        return Ok(page_of(row.params.as_deref(), row.result.as_deref())
            .into_iter()
            .collect());
    }

    if row.tool_name != WEB_BROWSE {
        return Ok(Vec::new());
    }

    let Some(DelegateRef {
        channel, turn_id, ..
    }) = delegate
    else {
        return Ok(Vec::new());
    };

    let children = db::query!(
        "SELECT tc.tool_name AS tool_name, tc.params AS params, tc.result AS result
         FROM tool_calls tc JOIN transcript tr ON tr.id = tc.transcript_id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id} ORDER BY tc.id ASC"
    )
    .select_as::<Child>()
    .await?;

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

/// v1 `_browser_page` (`turn_serializer_service.py:256-266`): a finished call names
/// its page in the stored result; a running one has no result, so its page is the
/// `url` it was opened with, when it was given one.
fn page_of(params: Option<&str>, result: Option<&str>) -> Option<Page> {
    match result.filter(|value| !value.is_empty()) {
        // An envelope that cannot be read is a call with no page listed — v1
        // logs it and moves on (`turn_serializer_service.py:262-266`).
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
