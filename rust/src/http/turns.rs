//! Turn projection — the database half of v1's
//! `services/turn_serializer_service.py`.
//!
//! One [`block`] builds the `TurnBlock` both `GET /api/threads/{id}` and
//! `GET /api/threads/batch` answer with, so a block from either route is the
//! same shape — v1 calls batch "a pure concatenation of the single-turn read".
//! Everything it reads is a table pass 2 already created: `transcript`,
//! `tool_calls`, `transcript_files`, `transcript_thinking`, `plan_tasks`,
//! `voice_transcript`, `threads`, `turn_executions`.
//!
//! Three things v1 emits are deliberately absent, because the primitive does
//! not exist in Rust yet. They stay null; they are never faked:
//!   * `segments` past the plain-text fallback v1 itself falls back to when the
//!     rich-media parser finds no span tags (v1 `services/rich_media_parser.py`);
//!   * attachment *liveness* — v1 drops an attachment whose file has gone from
//!     `data/documents/` (`FileMapperService`); Rust has no documents root yet,
//!     so every `transcript_files` row is reported;
//!   * `speaker` / `reply_from`, which v1 derives from the subtask ability and
//!     not from a column.

use crate::dto::contract::attachment::Attachment;
use crate::dto::contract::chip::{Chip, DelegateRef};
use crate::dto::contract::message::{Message, PlanTask, Thinking};
use crate::dto::contract::segment::Segment;
use crate::dto::response::threads::{ThreadSummary, TurnBlock};
use crate::http::rest;
use laravel::db::{self, FromRow};
use laravel::time::Timestamp;

const PREVIEW: usize = 200;

/// v1 `TurnSerializerService._COMPACTOR_TOOL` — never shown as a chip.
const COMPACTOR: &str = "chat_history_compactor";

/// v1 `Transcript._EXCLUDE_ROLES`: roles that never form a thread of their own.
pub const HIDDEN: [&str; 2] = ["subagent_return", "memory"];

#[derive(FromRow)]
struct Entry {
    id: i64,
    role: String,
    content: Option<String>,
    tool_call_id: Option<String>,
    created_at: Timestamp,
    epoch: i64,
    stamp: String,
    settled: bool,
    joined: bool,
}

#[derive(FromRow)]
struct Call {
    id: i64,
    transcript_id: i64,
    tool_name: String,
    params: Option<String>,
    summary: Option<String>,
    state: String,
    ended_at: Option<Timestamp>,
    child: Option<String>,
    child_turn: Option<i64>,
    child_state: Option<String>,
    child_open: Option<i64>,
}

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

/// The single turn-block getter. An unknown turn answers an empty block rather
/// than a 404 — v1 documents a surface that refetches turns it may have raced
/// away from (`endpoints/threads.py`, `response_dto["get"]`).
pub async fn block(channel: &str, turn_id: i64) -> laravel::Result<TurnBlock> {
    let rows = entries(channel, turn_id).await?;
    let latest = head(channel, turn_id).await?;
    let thread = meta(channel, turn_id).await?;
    let rows = trimmed(rows, &latest, channel);
    let messages = project(channel, turn_id, &rows).await?;

    let (first, last) = (rows.first(), rows.last());

    Ok(TurnBlock {
        turn_id,
        gist: thread.as_ref().and_then(|row| row.summary.clone()),
        preview: first
            .and_then(|entry| entry.content.as_deref())
            .unwrap_or_default()
            .chars()
            .take(PREVIEW)
            .collect(),
        last_activity_at: last.map(|entry| rest::iso(entry.created_at)),
        working: latest.as_ref().is_some_and(|head| head.open),
        duration_ms: first
            .zip(last)
            .map_or(0, |(first, last)| (last.epoch - first.epoch) * 1000),
        messages,
        type_: rest::type_of(channel).map(str::to_owned),
        channel: rest::type_of(channel).is_none().then(|| channel.to_owned()),
        crashed: latest.as_ref().is_some_and(|head| head.state == "crashed"),
        cancelled: latest
            .as_ref()
            .is_some_and(|head| head.state == "cancelled"),
        archived: thread.as_ref().is_some_and(|row| row.archived),
        project_id: thread.as_ref().and_then(|row| row.project_id),
        unread: thread.as_ref().is_some_and(|row| row.assisting),
    })
}

/// Every row of one thread, oldest first — v1 `Transcript.by_turn`. `stamp` is
/// the interface timestamp: `CHAT_TIMESTAMP_FMT` (`locale_service.py:127`)
/// applied `for_ui=true` (`turn_serializer_service.py:146`). Two things had to
/// be spelled out rather than copied:
/// - SQLite's `strftime` has NO `%b`, and an unrecognised conversion makes the
///   WHOLE call answer NULL — so every row of every turn failed to decode and
///   the read 500ed. The month name is therefore mapped from the month number.
///   This is the trap for any v1 format string being pushed into SQL: only the
///   SQLite substitution set (`%d %m %Y %H %M %s …`) is available.
/// - `for_ui=true` renders in the person's telemetry timezone
///   (`locale_service.py:159-163`), which this crate has no primitive for, so
///   `localtime` is the server's own zone — the one divergence the projection
///   cannot close from the database alone.
///   An unparseable stamp formats as `""`, which is v1's `format_date(…) or ""`.
async fn entries(channel: &str, turn_id: i64) -> laravel::Result<Vec<Entry>> {
    db::query!(
        "SELECT id, role, content, tool_call_id, created_at, settled, joined,
            CAST(strftime('%s', created_at) AS INTEGER) AS epoch,
            COALESCE(
                strftime('%d ', created_at, 'localtime')
                || CASE CAST(strftime('%m', created_at, 'localtime') AS INTEGER)
                       WHEN 1 THEN 'Jan' WHEN 2 THEN 'Feb' WHEN 3 THEN 'Mar'
                       WHEN 4 THEN 'Apr' WHEN 5 THEN 'May' WHEN 6 THEN 'Jun'
                       WHEN 7 THEN 'Jul' WHEN 8 THEN 'Aug' WHEN 9 THEN 'Sep'
                       WHEN 10 THEN 'Oct' WHEN 11 THEN 'Nov' ELSE 'Dec' END
                || ' ' || strftime('%H:%M', created_at, 'localtime'),
                '') AS stamp
         FROM transcript WHERE channel = {channel} AND turn_id = {turn_id}
         ORDER BY id ASC"
    )
    .select_as::<Entry>()
    .await
}

/// v1 `TurnExecution.cancelled_orphan_cutoff`: a cancelled turn's trailing,
/// reply-less input rows go — the person was shown nothing for them. The walk
/// stops at the first row that is not an unjoined user input, because a cancel
/// that lands after real content keeps every row already written.
fn trimmed(mut rows: Vec<Entry>, latest: &Option<Head>, channel: &str) -> Vec<Entry> {
    if latest.as_ref().map(|head| head.state.as_str()) != Some("cancelled") {
        return rows;
    }

    // v1 `TurnExecution.cancelled_orphan_cutoff`: a delegate turn's own rows are
    // never walked back — the cutoff only applies to a person's chat turn.
    if rest::delegate_type(channel).is_some() {
        return rows;
    }

    while rows
        .last()
        .is_some_and(|entry| entry.role == "user" && !entry.joined)
    {
        rows.pop();
    }

    rows
}

/// The kept rows in the message shape, with the batch loads v1 does in
/// `_rows_to_messages`: chips, attachments, thinking, plans, voice state. Each
/// load joins back to the turn rather than binding an id list — `db::query!`
/// binds a value, it does not splice one, so `IN ({ids})` is not available.
async fn project(channel: &str, turn_id: i64, rows: &[Entry]) -> laravel::Result<Vec<Message>> {
    // The child turn of each watchable delegate call comes from the CTE, which
    // mirrors `Transcript.delegate_turns` (`models/transcript.py:338-348`) —
    // including its `_CHILD_ROW_LAG` (`transcript.py:28`, one minute): a child's
    // input row may land AFTER the call's `ended_at`, so the upper bound is
    // `datetime(ended_at, '+1 minute')`, not `ended_at`. The two execution reads
    // key on `fc`, a row source: SQLite resolves a bare name in a subquery only
    // against tables, never against a select-list alias, so the previous form
    // failed to prepare (`no such column: child`).
    let calls = db::query!(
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
         SELECT tc.id AS id, tc.transcript_id AS transcript_id,
            tc.tool_name AS tool_name, tc.params AS params, tc.summary AS summary,
            tc.state AS state, tc.ended_at AS ended_at,
            fc.child AS child, fc.child_turn AS child_turn,
            (SELECT te.state FROM turn_executions te WHERE te.channel = fc.child
                AND te.turn_id = fc.child_turn ORDER BY te.id DESC LIMIT 1) AS child_state,
            (SELECT COUNT(*) FROM turn_executions te WHERE te.channel = fc.child
                AND te.turn_id = fc.child_turn AND te.ended_at IS NULL) AS child_open
         FROM tool_calls tc
         JOIN transcript tr ON tr.id = tc.transcript_id
         LEFT JOIN first_child fc ON fc.call_id = tc.id
         WHERE tr.channel = {channel} AND tr.turn_id = {turn_id} ORDER BY tc.id ASC"
    )
    .select_as::<Call>()
    .await?;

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
        // A delegate's input row is written under the tool's role yet is the
        // turn's input — the task the caller handed over — so it renders as a
        // user message (v1 `TurnSerializerService.serialize`).
        let role = match (&row.tool_call_id, row.joined) {
            (Some(_), _) | (None, true) => "user".to_owned(),
            (None, false) => row.role.clone(),
        };

        let user = role == "user";
        let content = row.content.clone().unwrap_or_default();

        let chips = calls
            .iter()
            .filter(|call| call.transcript_id == row.id && call.tool_name != COMPACTOR)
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
            turn_id: Some(turn_id),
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

/// One chip: v1 `_tool_call_chips`. The result stays off the chip — the
/// per-call read (`endpoints/tool_calls.rs`) returns it.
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
            (Some(channel), Some(turn)) => Some(DelegateRef {
                channel: channel.clone(),
                turn_id: turn,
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
                turn_id: (row.k > 0).then_some(row.k),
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
