use crate::dto::contract::attachment::Attachment;
use crate::dto::contract::message::ReplyFrom;
use crate::dto::query::threads::{Paged, ThreadActionQuery, ThreadBatchQuery, TurnTargetQuery};
use crate::dto::request::thread_settings::{
    ThreadArchiveChange, ThreadProjectChange, ThreadQueueEditChange, ThreadRenameChange,
    ThreadSettingsChange,
};
use crate::dto::response::threads::{
    QueuedMessage, ThreadArchive, ThreadBatch, ThreadProject, ThreadQueue, ThreadQueueEdit,
    ThreadRead, ThreadRename, ThreadSettings,
};
use crate::http::{rest, turns};
use laravel::db::{self, FromRow};
use laravel::prelude::*;
use laravel::time::Timestamp;

/// `POST /api/threads/archive/{id}` — make a thread read-only, or bring it back.
///
/// v1 `ThreadsArchive.post`. The `threads` row is the whole state: a thread with
/// no row is a 404, and archiving a turn that is still working is the 409 v1
/// words on `ThreadArchiveService.WORKING`. v1's second refusal — an answer still
/// owed by a subagent, `abilities/message_subagent.awaits_reply` — is not applied
/// here, because that ability is not ported. See the lane report.
pub async fn archive(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
    Valid(body): Valid<ThreadArchiveChange>,
) -> laravel::Result<Json<ThreadArchive>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let archived = body.archived;

    let Some(turn_id) = rest::turn(id.as_deref())? else {
        laravel::abort!(404, "Thread not found");
    };

    if archived && open(channel, turn_id).await? {
        laravel::abort!(
            409,
            "This thread is still working. Archive it once it finishes."
        );
    }

    let changed = db::query!(
        "UPDATE threads SET archived = {archived} WHERE channel = {channel}
         AND turn_id = {turn_id}"
    )
    .update()
    .await?
        > 0;

    if !changed {
        laravel::abort!(404, "Thread not found");
    }

    Ok(Json(ThreadArchive { turn_id, archived }))
}

/// `GET /api/threads/batch/{id}` — many turn blocks in one round-trip. v1
/// `ThreadsBatch.get`: the id is ignored, the page is the `id[]` list, and the
/// body is the plain single-turn read concatenated in the order given. A part
/// that names no turn is skipped (`t.isdigit()`), not an error.
pub async fn batch(
    Params(_id): Params<Option<String>>,
    Query(query): Query<ThreadBatchQuery>,
) -> laravel::Result<Json<ThreadBatch>> {
    rest::addressed_by_type(query.channel.as_deref())?;

    let channel = rest::channel(query.type_.as_deref())?;
    // One page shared by every part — v1 `ThreadsBatch.get`
    // (`api/actions/threads/batch.py:23-33`) reads `ThreadPage.from_query()` once and
    // hands the same `limit`/`before` to each `serialize()` call. An id that is not
    // all digits is skipped, as v1's `isdigit()` filter skips it.
    let page = query.page()?;
    let mut blocks = Vec::new();

    for part in query.id.unwrap_or_default() {
        let Ok(turn_id) = part.parse::<i64>() else {
            continue;
        };

        blocks.push(turns::block(channel, turn_id, &page).await?);
    }

    Ok(Json(ThreadBatch { blocks }))
}

/// `POST /api/threads/project/{id}` — file a thread under a project, or under
/// none for Uncategorised. v1 `ThreadsProject.post`: an archived thread refuses
/// (409), a project that does not exist is a 422 rather than a quiet unfile, and
/// a thread with no row is a 404.
pub async fn project(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
    Valid(body): Valid<ThreadProjectChange>,
) -> laravel::Result<Json<ThreadProject>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let number = body.project_id;

    let Some(turn_id) = rest::turn(id.as_deref())? else {
        laravel::abort!(404, "Thread not found");
    };

    if archived(channel, turn_id).await? {
        laravel::abort!(409, "This thread is archived. Restore it to continue.");
    }

    if let Some(wanted) = number {
        let known = db::query!("SELECT id FROM projects WHERE id = {wanted}")
            .select_one()
            .await?;

        if known.is_none() {
            laravel::abort!(422, "That project doesn't exist.");
        }
    }

    let filed = db::query!(
        "UPDATE threads SET project_id = {number} WHERE channel = {channel}
         AND turn_id = {turn_id}"
    )
    .update()
    .await?
        > 0;

    if !filed {
        laravel::abort!(404, "Thread not found");
    }

    Ok(Json(ThreadProject {
        turn_id,
        project_id: number,
    }))
}

/// `GET /api/threads/queue/{id}` — every message waiting on the channel, oldest
/// first. v1 `ThreadsQueue.get`: the id is ignored, the read is by channel
/// (`MessageQueue.on_channel`), each row carries the files it queued, and a row
/// linked to a tool call says who sent it (`abilities.subtask.reply_from`).
pub async fn queue(
    Params(_id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
) -> laravel::Result<Json<ThreadQueue>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;

    let rows = db::query!(
        "SELECT q.thread_id AS thread_id, q.role AS role, q.message AS message,
            q.files AS files, q.time AS time, q.tool_call_id AS tool_call_id,
            tc.tool_name AS tool_name, tc.summary AS summary, ag.type AS agent,
            (SELECT sp.summary FROM transcript fc JOIN tool_calls sp
                ON sp.id = CAST(fc.tool_call_id AS INTEGER)
                WHERE fc.channel = 'delegate:' || ag.type || ':' || ag.agent_id
                ORDER BY fc.id ASC LIMIT 1) AS spawn,
            th.summary AS thread_summary
         FROM message_queue q
         LEFT JOIN tool_calls tc ON tc.id = q.tool_call_id
         LEFT JOIN transcript caller ON caller.id = tc.transcript_id
         LEFT JOIN agents ag
            ON 'delegate:' || ag.type || ':' || ag.agent_id = caller.channel
         LEFT JOIN threads th ON th.channel = caller.channel AND th.turn_id = caller.turn_id
         WHERE q.channel = {channel} ORDER BY q.time ASC, q.id ASC"
    )
    .select_as::<Waiting>()
    .await?;

    let messages = rows
        .into_iter()
        .map(|row| {
            let attachments = paths(&row.files)
                .into_iter()
                .map(|path| turns::attached(&path))
                .collect::<Vec<Attachment>>();

            let reply_from = sender(&row, channel);

            QueuedMessage {
                thread_id: row.thread_id,
                role: row.role,
                message: row.message,
                attachments,
                time: rest::iso(row.time),
                reply_from,
            }
        })
        .collect();

    Ok(Json(ThreadQueue { messages }))
}

/// `POST /api/threads/read/{id}` — the person has read the thread up to its
/// newest row. Marking read is not writing into the thread, so v1 lets an
/// archived thread take it too; a thread with no row is a 404.
pub async fn read(
    Params(id): Params<Option<String>>,
    Query(scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<ThreadRead>> {
    let channel = rest::target(scope.type_.as_deref(), scope.channel.as_deref())?;

    let Some(turn_id) = rest::turn(id.as_deref())? else {
        laravel::abort!(404, "Thread not found");
    };

    let seen = db::query!(
        "UPDATE threads SET read_row_id = COALESCE(
            (SELECT MAX(id) FROM transcript WHERE channel = {channel}
             AND turn_id = {turn_id}), 0)
         WHERE channel = {channel} AND turn_id = {turn_id}"
    )
    .update()
    .await?
        > 0;

    if !seen {
        laravel::abort!(404, "Thread not found");
    }

    Ok(Json(ThreadRead {
        turn_id,
        unread: false,
    }))
}

/// `POST /api/threads/rename/{id}` — the thread's label, replacing the generated
/// one. v1 `ThreadsRename.post`: an archived thread refuses (409), a thread with
/// no row is a 404. The length ceiling is the request DTO's validation, not here.
pub async fn rename(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
    Valid(body): Valid<ThreadRenameChange>,
) -> laravel::Result<Json<ThreadRename>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let name = body.name.clone();

    let Some(turn_id) = rest::turn(id.as_deref())? else {
        laravel::abort!(404, "Thread not found");
    };

    if archived(channel, turn_id).await? {
        laravel::abort!(409, "This thread is archived. Restore it to continue.");
    }

    let named = db::query!(
        "UPDATE threads SET summary = {name} WHERE channel = {channel}
         AND turn_id = {turn_id}"
    )
    .update()
    .await?
        > 0;

    if !named {
        laravel::abort!(404, "Thread not found");
    }

    Ok(Json(ThreadRename {
        turn_id,
        gist: name,
    }))
}

/// `GET /api/threads/settings/{id}` — the model and thinking level the thread's
/// next message runs on. v1 `ThreadsSettings.get`: an unknown turn is a 404,
/// while the sentinel reads the channel's newest thread and a channel with no
/// thread yet answers the default with a null id.
pub async fn settings_get(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
) -> laravel::Result<Json<ThreadSettings>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let wanted = rest::turn(id.as_deref())?;

    let thread = match wanted {
        Some(turn_id) => held(channel, turn_id).await?,
        None => newest(channel).await?,
    };

    if wanted.is_some() && thread.is_none() {
        laravel::abort!(404, "Thread not found");
    }

    settings(thread).await
}

/// `POST /api/threads/settings/{id}` — change them; they apply from the thread's
/// next message on. The sentinel means the channel's newest thread, and with no
/// thread at all there is nothing to change (404). v1 `ThreadsSettings.post`.
pub async fn settings_post(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
    Valid(body): Valid<ThreadSettingsChange>,
) -> laravel::Result<Json<ThreadSettings>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let provider = body.provider_id;
    let level = body.thinking_level.clone();

    let current = rest::turn(id.as_deref())?;

    let found = match current {
        Some(turn_id) => Some(turn_id),
        None => newest(channel).await?.and_then(|thread| thread.turn_id),
    };

    let Some(turn_id) = found else {
        laravel::abort!(404, "Thread not found");
    };

    let stored = db::query!(
        "UPDATE threads SET provider_id = {provider}, thinking_level = {level}
         WHERE channel = {channel} AND turn_id = {turn_id}"
    )
    .update()
    .await?
        > 0;

    if !stored {
        laravel::abort!(404, "Thread not found");
    }

    settings(held(channel, turn_id).await?).await
}

/// `POST /api/threads/edit/{id}` — rewrite a message the person has waiting on
/// that lane, before the drain takes it. v1 tip `ThreadsEdit.post`
/// (`api/actions/threads/edit.py:55-67`): empty text is a 400 the front end can
/// show, a row the drain already took is a 409 rather than a silent rewrite of a
/// turn in flight, and the row is rewritten in place because a `wait=True`
/// caller's future is keyed by its id. Only the person's own row is editable —
/// an agent's waiting reply is not theirs to rewrite, hence `role = 'user'`.
pub async fn edit(
    Params(id): Params<Option<String>>,
    Query(scope): Query<ThreadActionQuery>,
    Valid(body): Valid<ThreadQueueEditChange>,
) -> laravel::Result<Json<ThreadQueueEdit>> {
    rest::addressed_by_type(scope.channel.as_deref())?;

    let channel = rest::channel(scope.type_.as_deref())?;
    let message = body.message.trim().to_string();

    if message.is_empty() {
        laravel::abort!(400, "A message can't be empty");
    }

    // v1 declares `id_type = int` with no sentinel, so a route mounted without an
    // id can only miss.
    let Some(turn_id) = rest::turn(id.as_deref())? else {
        laravel::abort!(404, "That message is not waiting.");
    };

    // v1 `MessageQueue.waiting(channel, "user", thread_id)` takes the first row
    // and saves it inside a transaction: one row, addressed by id.
    let waiting = db::query!(
        "SELECT id FROM message_queue WHERE channel = {channel} AND role = 'user'
         AND thread_id = {turn_id} ORDER BY id ASC LIMIT 1"
    )
    .select_one_as::<QueueRow>()
    .await?;

    let Some(row) = waiting else {
        laravel::abort!(
            409,
            "That message has already started, so it can't be edited."
        );
    };

    let row_id = row.id;

    db::query!("UPDATE message_queue SET message = {message} WHERE id = {row_id}")
        .update()
        .await?;

    // v1 then broadcasts `TurnSignal.queued(scope.type, turn_id)` so every open
    // surface refetches its pending list (`edit.py:66`). The crate has no
    // websocket surface yet — pass 6 — so the write lands without the signal.
    Ok(Json(ThreadQueueEdit { turn_id, message }))
}

#[derive(FromRow)]
struct QueueRow {
    id: i64,
}

#[derive(FromRow)]
struct Thread {
    turn_id: Option<i64>,
    provider_id: Option<i64>,
    thinking_level: String,
    archived: bool,
}

#[derive(FromRow)]
struct Waiting {
    thread_id: i64,
    role: String,
    message: String,
    files: Option<String>,
    time: Timestamp,
    tool_call_id: Option<i64>,
    tool_name: Option<String>,
    summary: Option<String>,
    agent: Option<String>,
    spawn: Option<String>,
    thread_summary: Option<String>,
}

/// v1 `Thread.of` — the thread row of one turn.
async fn held(channel: &str, turn_id: i64) -> laravel::Result<Option<Thread>> {
    db::query!(
        "SELECT turn_id AS turn_id, provider_id AS provider_id,
            thinking_level AS thinking_level, archived AS archived
         FROM threads WHERE channel = {channel} AND turn_id = {turn_id} LIMIT 1"
    )
    .select_one_as::<Thread>()
    .await
}

/// v1 `Thread.latest` — the channel's newest thread, sentinel id or none.
async fn newest(channel: &str) -> laravel::Result<Option<Thread>> {
    db::query!(
        "SELECT turn_id AS turn_id, provider_id AS provider_id,
            thinking_level AS thinking_level, archived AS archived
         FROM threads WHERE channel = {channel} ORDER BY turn_id DESC LIMIT 1"
    )
    .select_one_as::<Thread>()
    .await
}

async fn archived(channel: &str, turn_id: i64) -> laravel::Result<bool> {
    Ok(held(channel, turn_id)
        .await?
        .is_some_and(|thread| thread.archived))
}

/// v1 `TurnExecution.open_turn` — an execution of the turn's own input that has
/// not ended. A row with a null `input_id` is a reply into the turn, not the
/// turn running, exactly as v1's `_turn_rows` filter says.
async fn open(channel: &str, turn_id: i64) -> laravel::Result<bool> {
    let found = db::query!(
        "SELECT id FROM turn_executions WHERE channel = {channel}
            AND turn_id = {turn_id} AND input_id IS NOT NULL AND ended_at IS NULL
         ORDER BY id ASC LIMIT 1"
    )
    .select_one()
    .await?;

    Ok(found.is_some())
}

/// v1 `ThreadsSettings._body`. `thinking_level` is the thread's own, `auto`
/// where there is no thread; `provider_id` is the model the next message
/// actually runs on — the thread's while it is still configured, else the
/// selected provider, else the first configured one — and null only when no
/// provider is configured at all.
async fn settings(thread: Option<Thread>) -> laravel::Result<Json<ThreadSettings>> {
    let wanted = thread.as_ref().and_then(|thread| thread.provider_id);

    Ok(Json(ThreadSettings {
        provider_id: rest::chat_provider(wanted).await?,
        thinking_level: thread
            .as_ref()
            .map(|thread| thread.thinking_level.clone())
            .unwrap_or_else(|| "auto".to_owned()),
        turn_id: thread.as_ref().and_then(|thread| thread.turn_id),
    }))
}

/// v1 `json.loads(row.files) if row.files else []` — the queue keeps its uploads
/// as a JSON array of paths; an absent or unparseable list is the empty one.
fn paths(raw: &Option<String>) -> Vec<String> {
    let Some(raw) = raw.as_deref().filter(|value| !value.trim().is_empty()) else {
        return Vec::new();
    };

    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// v1 `abilities.subtask.reply_from`, for a waiting row: only a link on one of
/// the two channels a person's own turns run on names a sender at all, and the
/// call the link points at says which kind of one — a `message_parent` call is
/// the subagent that sent it, a `message_thread` call the thread that did,
/// anything else the delegate whose reply it is. A link whose call has been
/// purged keeps the shape with both fields null.
fn sender(row: &Waiting, channel: &str) -> Option<ReplyFrom> {
    if !matches!(channel, "user" | "schedule") || row.tool_call_id.is_none() {
        return None;
    }

    let Some(name) = row.tool_name.clone() else {
        return Some(ReplyFrom {
            tool_name: None,
            summary: None,
            kind: "reply".to_owned(),
        });
    };

    let (kind, tool_name, summary) = match name.as_str() {
        "message_parent" => (
            "message",
            row.agent.clone(),
            Some(row.spawn.clone().unwrap_or_default()),
        ),
        "message_thread" => (
            "thread",
            Some(name.clone()),
            Some(row.thread_summary.clone().unwrap_or_default()),
        ),
        _ => (
            "reply",
            Some(name.clone()),
            Some(row.summary.clone().unwrap_or_default()),
        ),
    };

    Some(ReplyFrom {
        tool_name,
        summary,
        kind: kind.to_owned(),
    })
}
