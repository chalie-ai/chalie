//! Turn projection — the database half of v1's
//! `services/turn_serializer_service.py`.
//!
//! Two reads, split the way v1 tip split them (`7c41a42b` and the commits before
//! it):
//!
//!   * [`block`] answers a thread's HEAD — `GET /api/threads/{id}`, and each part
//!     of `GET /api/threads/batch/{id}`, which v1 calls "a pure concatenation of
//!     the single read". It carries no conversation: the turn ids it hands out are
//!     paged, and each one is read on its own.
//!   * [`body`] answers one TURN — `GET /api/turns/{id}`, addressed by the row id
//!     `turns` named. Its `messages` come from [`project`], which loads chips,
//!     attachments, thinking, plans and voice state in one pass per kind, as v1's
//!     `_rows_to_messages` does.
//!
//! Everything read is a table pass 2 already created: `transcript`, `tool_calls`,
//! `transcript_files`, `transcript_thinking`, `plan_tasks`, `voice_transcript`,
//! `threads`, `turn_executions`.
//!
//! What v1 emits and this does not, because the primitive does not exist in Rust
//! yet. It stays null; it is never faked:
//!   * `segments` past the plain-text fallback v1 itself falls back to when the
//!     rich-media parser finds no span tags (v1 `services/rich_media_parser.py`);
//!   * attachment *liveness* — v1 drops an attachment whose file has gone from
//!     `data/documents/` (`FileMapperService`); Rust has no documents root yet,
//!     so every `transcript_files` row is reported;
//!   * `speaker` / `reply_from`, which v1 derives from the subtask ability and
//!     not from a column;
//!   * `context_size` and `questions` on the thread head, and a rich card's data:
//!     the first has no column in this crate's `threads` table, the second needs
//!     v1's process-global `AskUser` registry and its rich-media parser, neither of
//!     which is ported. `plan/api-read-shapes.md` records each one.

use crate::agent::mesh::COMPACTIONS;
use crate::dto::contract::attachment::Attachment;
use crate::dto::contract::chip::{Chip, DelegateRef};
use crate::dto::contract::message::{Message, PlanTask, Thinking};
use crate::dto::contract::segment::Segment;
use crate::dto::query::threads::ThreadPage;
use crate::dto::response::threads::{ThreadBlock, ThreadSummary, Turn};
use crate::http::rest;
use crate::models::tool_calls::{Call, ToolCall, ToolCallRead};
use crate::models::transcript::{Row, Transcript, TranscriptRead};
use laravel::db::{self, FromRow};
use laravel::time::Timestamp;

const PREVIEW: usize = 200;

/// v1 `TurnExecution.CRASHED` and `.CANCELLED` (`models/turn_execution.py`): how a
/// turn's last execution ended, which is what a thread head reports.
const CRASHED: &str = "crashed";
const CANCELLED: &str = "cancelled";

/// v1 `Transcript._EXCLUDE_ROLES`: roles that never form a thread of their own.
pub const HIDDEN: [&str; 2] = ["subagent_return", "memory"];

#[derive(FromRow)]
struct Link {
    transcript_id: i64,
    path: String,
}

#[derive(FromRow)]
struct Trace {
    transcript_id: i64,
    thinking_trace: Option<String>,
    duration_ms: i64,
    tokens: i64,
}

#[derive(FromRow)]
struct Task {
    transcript_id: i64,
    position: i64,
    title: String,
    task: String,
    status: String,
}

#[derive(FromRow)]
struct Speech {
    transcript_id: i64,
    file_path: Option<String>,
}

#[derive(FromRow)]
struct Head {
    state: String,
    open: bool,
}

/// The thread's own row. `assisting` is v1 `Thread.feed_states`' unread flag:
/// an assistant row newer than the row the person read up to.
#[derive(FromRow)]
pub struct Meta {
    pub summary: Option<String>,
    pub project_id: Option<i64>,
    pub assisting: bool,
    pub archived: bool,
}

/// v1 `Thread.of(channel, turn_id)` for everything the thread itself owns. The
/// feed reads the same columns for a whole page at once — see `listing`.
pub async fn meta(channel: &str, turn_id: i64) -> laravel::Result<Option<Meta>> {
    db::query!(
        "SELECT t.summary AS summary, t.project_id AS project_id,
            EXISTS (SELECT 1 FROM transcript tr WHERE tr.channel = t.channel
                AND tr.turn_id = t.turn_id AND tr.role = 'assistant'
                AND tr.id > t.read_row_id) AS assisting,
            t.archived AS archived
         FROM threads t WHERE t.channel = {channel} AND t.turn_id = {turn_id}"
    )
    .select_one_as::<Meta>()
    .await
}

/// How a turn's most recent execution ended, and whether one is still open —
/// v1's `_end_state` and `TurnExecution.open_turn` in a single read.
async fn head(channel: &str, turn_id: i64) -> laravel::Result<Option<Head>> {
    db::query!(
        "SELECT state AS state,
            EXISTS (SELECT 1 FROM turn_executions te WHERE te.channel = {channel}
                AND te.turn_id = {turn_id} AND te.input_id IS NOT NULL
                AND te.ended_at IS NULL) AS open
         FROM turn_executions WHERE channel = {channel} AND turn_id = {turn_id}
            AND input_id IS NOT NULL
         ORDER BY id DESC LIMIT 1"
    )
    .select_one_as::<Head>()
    .await
}

/// The thread's head — v1 tip `TurnSerializerService.serialize()`
/// (`services/turn_serializer_service.py:292-326`), the body of
/// `GET /api/threads/{id}` and of every part of `GET /api/threads/batch/{id}`.
///
/// What v1 tip took OUT of this payload is the whole point of the change: the read
/// no longer carries the conversation. It names the thread, how it stands, and the
/// ids of its newest turn-openers (`turns`, OLDEST FIRST, each one the transcript row
/// that opens a turn); the interface then reads the turns it actually renders through
/// `GET /api/turns/{id}`. An unknown thread still answers a block of nothing rather
/// than a 404 — v1 documents a surface that refetches a thread it may have raced away
/// from (`endpoints/threads.py`, `response_dto["get"]`).
pub async fn block(channel: &str, thread: i64, page: &ThreadPage) -> laravel::Result<ThreadBlock> {
    let latest = head(channel, thread).await?;
    let (turns, has_more) =
        Transcript::turn_starts(channel, thread, page.limit, page.before).await?;

    // v1 `serialize():301-304`: `kept = turns if before is not None else
    // _drop_trailing_cancelled_orphans(turns, latest)` — a cursor walk back through
    // history takes every id it is given; only the newest read sheds a cancelled
    // thread's trailing, unanswered turns. The OLDEST dropped id is then the ceiling
    // under which the preview, the activity stamp and the duration are read, and when
    // every turn is dropped there is no span at all — v1's `None if turns and not
    // kept`.
    let kept = match page.before {
        Some(_) => turns.to_vec(),
        None => shed_orphans(channel, &turns, &latest).await?,
    };
    let below = (kept.len() < turns.len()).then(|| turns[kept.len()]);
    let span = if turns.is_empty() || !kept.is_empty() {
        Transcript::span(channel, thread, below).await?
    } else {
        None
    };

    let state = meta(channel, thread).await?;
    let kind = rest::type_of(channel);
    let ended = latest.as_ref().map(|head| head.state.as_str());

    Ok(ThreadBlock {
        thread_id: thread,
        gist: state.as_ref().and_then(|row| row.summary.clone()),
        preview: span
            .as_ref()
            .and_then(|span| span.opener.as_deref())
            .unwrap_or_default()
            .chars()
            .take(PREVIEW)
            .collect(),
        // v1 answers `span[2]` — the stored stamp, verbatim. Not reformatted, so the
        // string is byte-identical to the row it came from.
        last_activity_at: span.as_ref().and_then(|span| span.last_at.clone()),
        working: latest.as_ref().is_some_and(|head| head.open),
        // v1 `_duration_ms` (`turn_serializer_service.py:286-288`) subtracts two
        // `parse_utc` reads; `strftime('%s')` reads those same naive stamps as UTC, so
        // the difference is the same number. An epoch SQLite cannot read answers a 0
        // duration here, where v1 raises — recorded in `plan/api-read-shapes.md`.
        duration_ms: span.as_ref().map_or(0, |span| {
            (span.last_epoch.unwrap_or(0) - span.first_epoch.unwrap_or(0)) * 1_000
        }),
        turns: kept,
        last_row_id: span.as_ref().and_then(|span| span.last_row_id).unwrap_or(0),
        has_more,
        type_: kind.map(str::to_owned),
        channel: kind.is_none().then(|| channel.to_owned()),
        crashed: ended == Some(CRASHED),
        cancelled: ended == Some(CANCELLED),
        archived: state.as_ref().is_some_and(|row| row.archived),
        project_id: state.as_ref().and_then(|row| row.project_id),
        unread: state.as_ref().is_some_and(|row| row.assisting),
        // v1 reads these two off things this crate does not have yet. The keys are
        // present because v1's DTO has them, and they answer their empty value rather
        // than a guess; `plan/api-read-shapes.md` records why for each.
        context_size: None,
        questions: Vec::new(),
    })
}

/// v1 tip `_drop_trailing_cancelled_orphans`
/// (`services/turn_serializer_service.py:274-284`), over the turn ids: while the
/// thread's newest execution was cancelled and the thread is not a delegate's, a
/// newest turn whose every row is an unanswered input is dropped and the walk goes
/// back one more. It stops at the first turn holding anything else, because a cancel
/// that lands after real content keeps every row already written.
async fn shed_orphans(
    channel: &str,
    turns: &[i64],
    latest: &Option<Head>,
) -> laravel::Result<Vec<i64>> {
    if !drops_orphans(latest, channel) {
        return Ok(turns.to_vec());
    }

    let mut kept = turns.to_vec();

    // v1 re-reads each candidate turn's rows to decide, one read per candidate —
    // bounded by the trailing run it is looking for.
    while let Some(last) = kept.last().copied() {
        if cutoff(&Transcript::turn_rows(last).await?) > 0 {
            break;
        }
        kept.pop();
    }

    Ok(kept)
}

/// v1 `TurnExecution.drops_orphans` (`models/turn_execution.py:84-86`): the state of
/// the thread's newest execution, and `delegate_type(channel) is None` — a delegate
/// turn's own rows are never walked back.
fn drops_orphans(latest: &Option<Head>, channel: &str) -> bool {
    latest.as_ref().is_some_and(|head| head.state == CANCELLED)
        && rest::delegate_type(channel).is_none()
}

/// v1 `TurnExecution.cancelled_orphan_cutoff` (`models/turn_execution.py:88-95`):
/// how many rows survive once the trailing run of unanswered inputs is cut back. `0`
/// is a turn the person was shown nothing for.
fn cutoff(rows: &[Row]) -> usize {
    rows.iter()
        .rposition(|row| !orphan(row))
        .map_or(0, |survivor| {
            survivor + 1
        })
}

/// A row typed and never answered: `("user", joined = false)` once [`relabel`] has
/// had it — v1's `rows[cutoff - 1] == ("user", False)` test.
fn orphan(row: &Row) -> bool {
    !row.joined && relabel(row) == "user"
}

/// v1 `TurnSerializerService._relabel_roles` (`turn_serializer_service.py:267-272`):
/// a delegate's input row is written under the tool's role yet IS the turn's input —
/// the task the caller handed over — and a joined row is an input appended to the one
/// before it. Both render as a user message.
fn relabel(row: &Row) -> &str {
    match (row.tool_call_id.as_deref(), row.joined) {
        (Some(_), _) | (None, true) => "user",
        (None, false) => &row.role,
    }
}

/// One turn, read on its own — v1 tip `TurnSerializerService.turn(turn_id, fields)`
/// (`services/turn_serializer_service.py:329-335`), the payload of
/// `GET /api/turns/{id}`. `None`, which the route answers 404, when no transcript row
/// carries that id or when that row belongs to no thread: v1's `Transcript.turn_rows`
/// returns `[]` for both.
///
/// What v1 does NOT do is check that the row OPENS a turn — a row in the middle of a
/// turn answers that row up to the next opener, and the same happens here.
/// `thread_id` is that row's own thread: v1's `rows[0]["turn_id"]`, the transcript
/// column this crate's schema still names `turn_id`.
pub async fn body(start: i64, fields: &[String]) -> laravel::Result<Option<Turn>> {
    let rows = Transcript::turn_rows(start).await?;

    let Some(first) = rows.first() else {
        return Ok(None);
    };

    let messages = project(&first.channel, first.turn, &rows, fields).await?;

    Ok(Some(Turn {
        turn_id: start,
        thread_id: first.turn,
        messages,
    }))
}

/// The kept rows in the message shape, with the batch loads v1 does in
/// `_rows_to_messages`: chips, attachments, thinking, plans, voice state. Each
/// load joins back to the turn rather than binding an id list — `db::query!`
/// binds a value, it does not splice one, so `IN ({ids})` is not available.
///
/// `fields` is the whitelist of tool-call argument names the chips may carry, v1
/// tip's `?fields=` (`api/endpoints/turns.py:17-22`); it reaches the database as
/// the `json_extract` list of [`ToolCallRead::chips`], so an argument that was not
/// asked for is never read, let alone filtered out afterwards.
async fn project(
    channel: &str,
    turn_id: i64,
    rows: &[Row],
    fields: &[String],
) -> laravel::Result<Vec<Message>> {
    // The chips come from the model, v1 `ToolCall.chips`
    // (`models/tool_call.py:87-97`): one read, of which SQLite picks only the
    // argument names in `fields` (`json_object`/`json_extract`), and which never
    // touches `result`. v1 scopes that read to the ids of the rows it is rendering;
    // the join to `transcript` on the turn's channel and thread is the same set of
    // rows, because these are that turn's rows.
    let calls = ToolCall::chips(channel, turn_id, fields).await?;

    let links = db::query!(
        "SELECT tf.transcript_id AS transcript_id, tf.path AS path FROM transcript_files tf
         JOIN transcript tr ON tr.id = tf.transcript_id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id} AND tr.role = 'user'
         ORDER BY tf.rowid ASC"
    )
    .select_as::<Link>()
    .await?;

    let traces = db::query!(
        "SELECT tt.transcript_id AS transcript_id, tt.thinking_trace AS thinking_trace,
            tt.duration_ms AS duration_ms, tt.tokens AS tokens FROM transcript_thinking tt
         JOIN transcript tr ON tr.id = tt.transcript_id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id} ORDER BY tt.id ASC"
    )
    .select_as::<Trace>()
    .await?;

    let tasks = db::query!(
        "SELECT pt.transcript_id AS transcript_id, pt.position AS position,
            pt.title AS title, pt.task AS task, pt.status AS status FROM plan_tasks pt
         JOIN transcript tr ON tr.id = pt.transcript_id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id}
            AND tr.role = 'user' AND tr.joined = 0 ORDER BY pt.id ASC"
    )
    .select_as::<Task>()
    .await?;

    let spoken = db::query!(
        "SELECT vt.transcript_id AS transcript_id, vt.file_path AS file_path
         FROM voice_transcript vt JOIN transcript tr ON tr.id = vt.transcript_id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id}
            AND tr.role = 'assistant' AND tr.settled = 1"
    )
    .select_as::<Speech>()
    .await?;

    let mut messages = Vec::with_capacity(rows.len());

    for row in rows {
        let role = relabel(row).to_owned();

        let user = role == "user";
        let content = row.content.clone().unwrap_or_default();

        let chips = calls
            .iter()
            // v1 tip `_tool_call_chips` (`turn_serializer_service.py:116-132`) drops
            // `services/turn_compaction_service.py:12` `COMPACTIONS` — the two
            // compaction calls a model never made. The crate already names that pair
            // (`agent::mesh::COMPACTIONS`), so the filter reads it there instead of
            // re-declaring a name; pre-tip v1 hid only the old `chat_history_compactor`.
            .filter(|call| {
                call.transcript_id == row.id && !COMPACTIONS.contains(&call.tool_name.as_str())
            })
            .map(chip)
            .collect::<Vec<Chip>>();

        let attached = links
            .iter()
            .filter(|link| link.transcript_id == row.id)
            .map(attachment)
            .collect::<Vec<Attachment>>();

        let thought = traces
            .iter()
            .filter(|trace| trace.transcript_id == row.id)
            .collect::<Vec<&Trace>>();

        let opened = tasks
            .iter()
            .filter(|task| task.transcript_id == row.id)
            .map(|task| PlanTask {
                number: task.position,
                title: task.title.clone(),
                task: task.task.clone(),
                status: task.status.clone(),
            })
            .collect::<Vec<PlanTask>>();

        let voice = (!user && row.settled).then(|| {
            spoken
                .iter()
                .find(|line| line.transcript_id == row.id)
                .map(|line| {
                    if line.file_path.is_some() {
                        "ready"
                    } else {
                        "failed"
                    }
                    .to_owned()
                })
        });

        messages.push(Message {
            id: row.id.to_string(),
            role,
            content: content.clone(),
            timestamp: row.stamp.clone(),
            created_at: rest::iso(row.created_at),
            attachments: (user && !attached.is_empty()).then_some(attached),
            tool_calls: (!chips.is_empty()).then_some(chips),
            segments: (!user).then(|| match content.is_empty() {
                false => vec![Segment {
                    type_: "text".to_owned(),
                    content: Some(content.clone()),
                    tag: None,
                    synthesis: None,
                    payload: None,
                    created_at: None,
                }],
                true => Vec::new(),
            }),
            settled: (!user).then_some(row.settled),
            joined: user.then_some(row.joined),
            speaker: None,
            reply_from: None,
            voice_state: voice.flatten(),
            thinking: (!thought.is_empty()).then(|| Thinking {
                traces: thought
                    .iter()
                    .map(|trace| trace.thinking_trace.clone().unwrap_or_default())
                    .collect(),
                duration_ms: thought.iter().map(|trace| trace.duration_ms).sum(),
                tokens: thought.iter().map(|trace| trace.tokens).sum(),
            }),
            plan: (user && !opened.is_empty()).then_some(opened),
        });
    }

    Ok(messages)
}

/// One chip: v1 `_tool_call_chips` (`turn_serializer_service.py:116-132`) — the
/// ability, its summary, its lifecycle, the delegate it spawned, and `params`.
///
/// What is NOT on it is v1 tip's whole point: no `result`, and only the argument
/// names the whitelist asked for — picked out by SQLite, not trimmed here.
/// The per-call read (`endpoints/tool_calls.rs`) answers the full record, `card`
/// included, when the row is opened.
fn chip(call: &Call) -> Chip {
    Chip {
        id: call.id,
        tool_name: call.tool_name.clone(),
        params: call
            .params
            .as_deref()
            .and_then(|value| serde_json::from_str(value).ok())
            .unwrap_or(serde_json::Value::Null),
        summary: call.summary.clone().unwrap_or_default(),
        state: call.state.clone(),
        ended_at: call.ended_at.map(rest::iso),
        delegate: match (&call.child, call.child_turn) {
            (Some(channel), Some(thread)) => Some(DelegateRef {
                channel: channel.clone(),
                thread_id: thread,
                working: call.child_open.unwrap_or(0) > 0,
                crashed: call.child_state.as_deref() == Some("crashed"),
                cancelled: call.child_state.as_deref() == Some("cancelled"),
            }),
            _ => None,
        },
    }
}

/// v1 `_fetch_attachments_for_transcripts` — the inline-serving preview URL,
/// the basename, and a mime type read off the extension. v1 asks Python's
/// `mimetypes`; [`mime`] is the same table for what a chat actually carries.
/// v1 `turn_serializer_service.attachment_of`, for a path that is not on a
/// transcript row — the queue keeps its own uploads as a JSON list of the same
/// stored paths. Same shape, same no-liveness-check caveat.
pub fn attached(path: &str) -> Attachment {
    let kind = mime(path);

    Attachment {
        filename: path.rsplit('/').next().unwrap_or_default().to_owned(),
        mime_type: kind.to_owned(),
        is_image: kind.starts_with("image/"),
        url: format!("/api/files/preview/{}", encode(path)),
    }
}

fn attachment(link: &Link) -> Attachment {
    let path = link.path.replace('\\', "/");
    let kind = mime(&path);

    Attachment {
        filename: path.rsplit('/').next().unwrap_or_default().to_owned(),
        mime_type: kind.to_owned(),
        is_image: kind.starts_with("image/"),
        url: format!("/api/files/preview/{}", encode(&path)),
    }
}

fn mime(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or_default().to_lowercase();

    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "html" | "htm" => "text/html",
        "doc" | "docx" => "application/msword",
        "xls" | "xlsx" => "application/vnd.ms-excel",
        _ => "application/octet-stream",
    }
}

/// The preview URL's path is percent-encoded the way v1's
/// `urllib.parse.quote(relpath)` leaves it: unreserved characters and `/`
/// stay, everything else becomes `%XX`.
/// Which project a feed page is restricted to — v1 `ThreadsEndpoint._project_filter`:
/// no filter, a named project, or `project=none` for Uncategorised.
pub enum Filed {
    Any,
    Under(i64),
    Unfiled,
}

/// The collapsed feed: v1 `Transcript.recent_threads` + `count_turns` +
/// `Thread.feed_states` + `bulk_gists`. One page key query carries every filter
/// v1 appends to its HAVING (the cancelled reply-less orphan, the archived
/// flag, the project, the search term) as `NULL`-guarded binds, because
/// `db::query!` writes one fixed statement; the three loads that follow are
/// v1's own, keyed on the page. Returns the newest-activity page and the
/// channel's matching turn count.
pub async fn listing(
    channel: &str,
    type_: &str,
    term: Option<&str>,
    archived: Option<bool>,
    filed: Filed,
    per_page: u64,
    offset: u64,
) -> laravel::Result<(Vec<ThreadSummary>, u64)> {
    let hidden = HIDDEN;

    let needle = term
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));
    let archived = archived.map(i64::from);
    let project = match filed {
        Filed::Under(number) => Some(number),
        _ => None,
    };
    let unfiled = matches!(filed, Filed::Unfiled);

    let rows = db::query!(
        "SELECT COALESCE(turn_id, -id) AS k, MAX(id) AS last_id,
            MAX(created_at) AS activity, COUNT(*) AS row_count,
            (SELECT s.content FROM transcript s WHERE s.channel = {channel}
                AND s.role NOT IN ({...hidden})
                AND COALESCE(s.turn_id, -s.id) = COALESCE(turn_id, -id)
                ORDER BY s.id ASC LIMIT 1) AS opener
         FROM transcript
         WHERE channel = {channel} AND role NOT IN ({...hidden})
         GROUP BY COALESCE(turn_id, -id)
         HAVING NOT (MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0
             AND MAX(COALESCE((SELECT te.state FROM turn_executions te
                 WHERE te.channel = transcript.channel AND te.turn_id = transcript.turn_id
                 ORDER BY te.id DESC LIMIT 1), '')) = 'cancelled')
             AND ({archived} IS NULL OR COALESCE(MAX(thread_id) IN
                 (SELECT th.id FROM threads th WHERE th.archived = 1), 0) = {archived})
             AND ({unfiled} = 0 OR COALESCE(MAX(thread_id) IN
                 (SELECT th.id FROM threads th WHERE th.project_id IS NOT NULL), 0) = 0)
             AND ({project} IS NULL OR COALESCE(MAX(thread_id) IN
                 (SELECT th.id FROM threads th WHERE th.project_id = {project}), 0) = 1)
             AND ({needle} IS NULL OR MAX(CASE WHEN role = 'user' AND content LIKE {needle}
                 THEN 1 ELSE 0 END) = 1
                 OR MAX(COALESCE((SELECT 1 FROM threads th WHERE th.id = transcript.thread_id
                     AND th.summary LIKE {needle}), 0)) = 1)
         ORDER BY MAX(id) DESC LIMIT {per_page} OFFSET {offset}"
    )
    .select_as::<Digest>()
    .await?;

    if rows.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let keys = rows.iter().map(|row| row.k).collect::<Vec<i64>>();

    // v1 `count_turns` — the one authority for the page position, so it re-runs
    // the identical HAVING over the whole channel rather than trusting `rows`.
    let total = db::query!(
        "SELECT COUNT(*) AS rows FROM (
            SELECT COALESCE(turn_id, -id) AS k FROM transcript
            WHERE channel = {channel} AND role NOT IN ({...hidden})
            GROUP BY COALESCE(turn_id, -id)
            HAVING NOT (MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0
                AND MAX(COALESCE((SELECT te.state FROM turn_executions te
                    WHERE te.channel = transcript.channel AND te.turn_id = transcript.turn_id
                    ORDER BY te.id DESC LIMIT 1), '')) = 'cancelled')
                AND ({archived} IS NULL OR COALESCE(MAX(thread_id) IN
                    (SELECT th.id FROM threads th WHERE th.archived = 1), 0) = {archived})
                AND ({unfiled} = 0 OR COALESCE(MAX(thread_id) IN
                    (SELECT th.id FROM threads th WHERE th.project_id IS NOT NULL), 0) = 0)
                AND ({project} IS NULL OR COALESCE(MAX(thread_id) IN
                    (SELECT th.id FROM threads th WHERE th.project_id = {project}), 0) = 1)
                AND ({needle} IS NULL OR MAX(CASE WHEN role = 'user' AND content LIKE {needle}
                    THEN 1 ELSE 0 END) = 1
                    OR MAX(COALESCE((SELECT 1 FROM threads th WHERE th.id = transcript.thread_id
                        AND th.summary LIKE {needle}), 0)) = 1)
        )"
    )
    .select_one()
    .await?
    .and_then(|row| row.try_get::<i64>("rows").ok())
    .unwrap_or(0) as u64;

    // A turn_id is only unique per channel, and the legacy singleton keys are
    // negative, so the thread row is looked up on both halves at once.
    let flags = db::query!(
        "SELECT th.turn_id AS k, th.project_id AS project_id,
            EXISTS (SELECT 1 FROM transcript tr WHERE tr.channel = th.channel
                AND tr.turn_id = th.turn_id AND tr.role = 'assistant'
                AND tr.id > th.read_row_id) AS assisting,
            th.summary AS summary
         FROM threads th WHERE th.channel = {channel}
            AND th.turn_id IN ({...keys})"
    )
    .select_as::<State>()
    .await?;

    let page = rows
        .into_iter()
        .map(|row| {
            let found = flags.iter().find(|state| row.k > 0 && state.k == row.k);

            ThreadSummary {
                // v1 `_summaries` (`api/endpoints/threads.py:139-151`) keys the row
                // on the thread's id — `thread_id=turn_id`, the group key of
                // `Transcript.recent_threads`, under the renamed field.
                thread_id: (row.k > 0).then_some(row.k),
                last_activity_at: row.activity.map(rest::iso),
                preview: row
                    .opener
                    .unwrap_or_default()
                    .chars()
                    .take(PREVIEW)
                    .collect(),
                row_count: row.row_count,
                gist: found.and_then(|state| state.summary.clone()),
                type_: type_.to_owned(),
                project_id: found.and_then(|state| state.project_id),
                unread: found.is_some_and(|state| state.assisting),
                // Not reproducible yet: v1 answers it from `threads.context_size`
                // (`api/endpoints/threads.py:149`, read by `Thread.feed_states`,
                // `models/thread.py:183`); this crate's `threads` table has no such
                // column, and `agent/mesh.rs:532-535` states the same residue for the
                // turn loop. The key is on the wire, always null.
                context_size: None,
            }
        })
        .collect();

    Ok((page, total))
}

#[derive(FromRow)]
struct Digest {
    k: i64,
    activity: Option<Timestamp>,
    row_count: i64,
    opener: Option<String>,
}

#[derive(FromRow)]
struct State {
    k: i64,
    project_id: Option<i64>,
    assisting: bool,
    summary: Option<String>,
}

fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());

    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }

    out
}
