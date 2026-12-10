use laravel::db::{self, FromRow};
use laravel::model::model;
use laravel::time::Timestamp;

use crate::services::locale::{CHAT_TIMESTAMP_FMT, shared_locale};

#[model(table = "transcript")]
pub struct Transcript {
    pub id: i64,
    pub channel: String,
    pub role: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    #[default]
    pub internal: Option<bool>,
    pub deliberation_score: Option<f64>,
    pub created_at: Timestamp,
    #[default]
    pub xml_migrated: bool,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub location_name: Option<String>,
    pub turn_id: Option<i64>,
    #[default]
    pub settled: bool,
    #[default]
    pub joined: bool,
    pub thread_id: Option<i64>,
}

/// The paging half of the two reads v1's `TurnSerializerService` serves: which
/// turns a thread read returns (`turn_starts`), what a thread's head reports
/// about them (`span`), and which rows one turn read returns (`turn_rows`).
///
/// They live here, on the model, because `GET /api/threads/{id}` and
/// `GET /api/threads/batch` page a thread the same way — v1 keeps the same three
/// classmethods on its `Transcript` model (`models/transcript.py:244-291`) for
/// exactly that reason.
// The three reads are the framework's async queries, so they stay `async fn` here;
// the futures are awaited in the handler that made them and never handed to another
// thread, so the `+ Send` bound clippy asks for has nothing to protect. Logged as a
// fork in `rust/plan/agent-style-forks.md`.
#[allow(async_fn_in_trait)]
pub trait TranscriptRead {
    /// v1 `Transcript.turn_starts` (`models/transcript.py:244-258`): the ids of
    /// the rows that OPEN a turn in this thread, read newest-first in SQL and
    /// reversed on the way out, with whether more turns sit behind them.
    ///
    /// `limit` is the caller's `?limit`, `None` meaning every turn — v1's
    /// `LIMIT -1`. `before` is `?before`, a row id the page must sit below. The
    /// `UNION` branch is not decoration: a thread whose oldest row is not a turn
    /// opening (a delegate's input row, a joined row) would otherwise never have
    /// its first turn listed at all.
    async fn turn_starts(
        channel: &str,
        thread: i64,
        limit: Option<i64>,
        before: Option<i64>,
    ) -> laravel::Result<(Vec<i64>, bool)>;

    /// v1 `Transcript.thread_span` (`models/transcript.py:278-291`): the opener,
    /// the first and last activity, and the newest row of the thread, optionally
    /// below one row. `None` when the thread has no rows at all — the same
    /// `row[1] is None or row[2] is None` test v1 makes.
    async fn span(channel: &str, thread: i64, below: Option<i64>) -> laravel::Result<Option<Span>>;

    /// v1 `Transcript.turn_rows` (`models/transcript.py:260-276`): every row of
    /// the turn the row `start` opens, from that row up to the next turn
    /// opening. Empty for an unknown row, and for a row that opens no turn.
    async fn turn_rows(start: i64) -> laravel::Result<Vec<Row>>;
}

/// One transcript row in the shape a turn read answers it. `stamp` is the
/// interface timestamp — `CHAT_TIMESTAMP_FMT` (`locale_service.py:127`) applied
/// `for_ui=true` (`turn_serializer_service.py:91-99`) — and it is rendered in
/// Rust, in the reader's telemetry timezone, by [`Locale::format_at`]. That is
/// D17 (`rust/plan/decisions-15-28.md` row 90): the row is stored UTC and only
/// ever rendered in the zone the heartbeat reported, which SQLite cannot know,
/// so the projection reads the instant and this module does the formatting.
/// Handing SQLite a `+NN:MM` modifier instead was rejected: the offset of a
/// zone is not constant across a page of rows, so the rows either side of a DST
/// change would render with the wrong clock. The offset now comes from jiff per
/// row.
///
/// What the projection still does in SQL is the `epoch` (`strftime('%s', …)`),
/// which is a duration input, not a rendering. An unrenderable stamp — one the
/// year guard in [`Locale::format_at`] rejects — comes back as `""`, which is
/// v1's `format_date(…) or ""`.
///
/// `turn` is the row's turn NUMBER — the thread key, never a row id. It is not
/// an `Option` because [`TranscriptRead::turn_rows`] returns only rows inside
/// one turn's window, which a row with no turn number can never be in.
#[derive(Debug, Clone, FromRow)]
pub struct Row {
    pub id: i64,
    pub channel: String,
    pub turn: i64,
    pub role: String,
    pub content: Option<String>,
    pub tool_call_id: Option<String>,
    pub created_at: Timestamp,
    pub settled: bool,
    pub joined: bool,
    pub epoch: i64,
    pub stamp: String,
}

/// What a thread's head reports about its rows — v1 `thread_span`'s 4-tuple
/// (`models/transcript.py:281-291`), named. The two epochs are those same two
/// rows' `created_at` read as seconds: v1 subtracts
/// `parse_utc(span[2]) - parse_utc(span[1])` in Python
/// (`turn_serializer_service.py:286-288`), and SQLite's `strftime('%s', …)`
/// reads a naive stamp as UTC exactly as `parse_utc` does.
#[derive(Debug, Clone, FromRow)]
pub struct Span {
    pub opener: Option<String>,
    pub first_at: Option<String>,
    pub last_at: Option<String>,
    pub last_row_id: Option<i64>,
    pub first_epoch: Option<i64>,
    pub last_epoch: Option<i64>,
}

#[derive(FromRow)]
struct Start {
    id: Option<i64>,
}

#[derive(FromRow)]
struct Head {
    channel: String,
    turn: Option<i64>,
}

#[derive(FromRow)]
struct Next {
    next: Option<i64>,
}

/// The turn read before its stamp is rendered — [`Row`] without the one field
/// that cannot come out of SQLite (D17: it depends on the reader's zone).
#[derive(FromRow)]
struct Stored {
    id: i64,
    channel: String,
    turn: i64,
    role: String,
    content: Option<String>,
    tool_call_id: Option<String>,
    created_at: Timestamp,
    settled: bool,
    joined: bool,
    epoch: i64,
}

// v1 `Transcript._TURN_START` (`models/transcript.py:54`) is written out inline
// in the two statements below, because `db::query!` BINDS a `{hole}`, it never
// splices SQL text, so that predicate cannot be a shared `const`. Every turn
// read in the crate states it: keep the copies in step.
impl TranscriptRead for Transcript {
    async fn turn_starts(
        channel: &str,
        thread: i64,
        limit: Option<i64>,
        before: Option<i64>,
    ) -> laravel::Result<(Vec<i64>, bool)> {
        // v1 `:253`: read one row past the page, so `has_more` is a fact of the
        // read rather than a guess. `-1` is SQLite for "no limit".
        let cap = limit.map_or(-1, |wanted| wanted.saturating_add(1));

        let rows = db::query!(
            "SELECT id FROM transcript
                WHERE channel = {channel} AND turn_id = {thread}
                    AND (role = 'user' OR tool_call_id IS NOT NULL) AND joined = 0
                    AND ({before} IS NULL OR id < {before})
             UNION
             SELECT MIN(id) AS id FROM transcript
                WHERE channel = {channel} AND turn_id = {thread}
                    AND ({before} IS NULL OR id < {before})
             ORDER BY id DESC LIMIT {cap}"
        )
        .select_as::<Start>()
        .await?;

        let mut ids = rows
            .into_iter()
            .filter_map(|row| row.id)
            .collect::<Vec<i64>>();

        let has_more =
            limit.is_some_and(|wanted| i64::try_from(ids.len()).is_ok_and(|found| found > wanted));
        ids.truncate(usize::try_from(limit.unwrap_or(i64::MAX)).unwrap_or(usize::MAX));
        // v1 returns `reversed(ids[:limit])` — oldest first, so a client appends
        // the turns it fetches next without sorting anything.
        ids.reverse();

        Ok((ids, has_more))
    }

    async fn span(channel: &str, thread: i64, below: Option<i64>) -> laravel::Result<Option<Span>> {
        // Six subselects over one scope with no FROM — v1's single round-trip
        // (`models/transcript.py:282-287`) with its four plus the two epoch
        // reads. The scope is repeated textually because a SQL fragment cannot be
        // bound; v1 repeats its parameter tuple four times for the same reason.
        let span = db::query!(
            "SELECT
                (SELECT content FROM transcript WHERE channel = {channel}
                    AND turn_id = {thread} AND ({below} IS NULL OR id < {below})
                    ORDER BY id LIMIT 1) AS opener,
                (SELECT created_at FROM transcript WHERE channel = {channel}
                    AND turn_id = {thread} AND ({below} IS NULL OR id < {below})
                    ORDER BY id LIMIT 1) AS first_at,
                (SELECT created_at FROM transcript WHERE channel = {channel}
                    AND turn_id = {thread} AND ({below} IS NULL OR id < {below})
                    ORDER BY id DESC LIMIT 1) AS last_at,
                (SELECT MAX(id) FROM transcript WHERE channel = {channel}
                    AND turn_id = {thread}
                    AND ({below} IS NULL OR id < {below})) AS last_row_id,
                (SELECT CAST(strftime('%s', created_at) AS INTEGER) FROM transcript
                    WHERE channel = {channel} AND turn_id = {thread}
                    AND ({below} IS NULL OR id < {below})
                    ORDER BY id LIMIT 1) AS first_epoch,
                (SELECT CAST(strftime('%s', created_at) AS INTEGER) FROM transcript
                    WHERE channel = {channel} AND turn_id = {thread}
                    AND ({below} IS NULL OR id < {below})
                    ORDER BY id DESC LIMIT 1) AS last_epoch"
        )
        .select_one_as::<Span>()
        .await?;

        Ok(span.filter(|row| row.first_at.is_some() && row.last_at.is_some()))
    }

    async fn turn_rows(start: i64) -> laravel::Result<Vec<Row>> {
        let head = db::query!(
            "SELECT channel AS channel, turn_id AS turn FROM transcript WHERE id = {start}"
        )
        .select_one_as::<Head>()
        .await?;

        // v1 `:266`: no row, or a row with no turn number of its own, is no turn.
        let Some(Head {
            channel,
            turn: Some(turn),
        }) = head
        else {
            return Ok(Vec::new());
        };

        let next = db::query!(
            "SELECT MIN(id) AS next FROM transcript
                WHERE channel = {channel} AND turn_id = {turn} AND id > {start}
                    AND (role = 'user' OR tool_call_id IS NOT NULL) AND joined = 0"
        )
        .select_one_as::<Next>()
        .await?
        .and_then(|row| row.next);

        let stored = db::query!(
            "SELECT id, channel AS channel, turn_id AS turn, role, content,
                tool_call_id, created_at, settled, joined,
                CAST(strftime('%s', created_at) AS INTEGER) AS epoch
             FROM transcript
             WHERE channel = {channel} AND turn_id = {turn} AND id >= {start}
                AND ({next} IS NULL OR id < {next})
             ORDER BY id ASC"
        )
        .select_as::<Stored>()
        .await?;

        // The stamp is rendered here, per row, in the reader's zone (D17).
        let locale = shared_locale();
        Ok(stored
            .into_iter()
            .map(|row| Row {
                stamp: locale
                    .format_at(row.created_at, CHAT_TIMESTAMP_FMT, true)
                    .unwrap_or_default(),
                id: row.id,
                channel: row.channel,
                turn: row.turn,
                role: row.role,
                content: row.content,
                tool_call_id: row.tool_call_id,
                created_at: row.created_at,
                settled: row.settled,
                joined: row.joined,
                epoch: row.epoch,
            })
            .collect())
    }
}
