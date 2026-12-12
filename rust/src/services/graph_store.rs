//! v1's `DataGraphRow` SQLite access, as the production [`GraphRows`] implementor.
//!
//! Parity oracle is the shipped 1.4.5 app, cited by absolute path throughout.
//!
//! | v1 | what it is there | what it is here |
//! |---|---|---|
//! | `models/data_graph.py:93-96` | `live(kind)`: `filter("kind").filter("active", 1).filter("deleted_at", None, "IS")` | [`GraphRows::live`] over [`LIVE_SQL`] |
//! | `models/data_graph.py:98-119` | `search(query, k)`'s raw `MATCH` cursor | [`GraphRows::fts`] over [`FTS_SEARCH_SQL`], D-GS-7 |
//! | `models/data_graph.py:136-144` → `models/model.py:113-118` | `reinforce()`'s write through `save()` of an existing id | [`GraphRows::confirm`] over [`CONFIRM_SQL`], D-GS-4 |
//! | `models/model.py:105-112` | `save()`'s insert of a row with no id, answered by `cursor.lastrowid` | [`GraphRows::insert`] over [`INSERT_ROW_SQL`] |
//! | `models/data_graph.py:81-91` → `services/_fts_delete.py:19-39` | `_purge_search_index` → `fts5_external_delete`, whose `except` falls back to a plain `DELETE` at `:36-39` | [`GraphRows::unpost`] over [`FTS_DELETE_SQL`] then [`FTS_FALLBACK_SQL`] |
//! | `services/search_expander_service.py:122-146` | `_process_row`: one read on `Database.conn()` (`:123`), then `with Database.transaction() as conn` (`:145-146`) | [`GraphRows::repost`], overridden onto one connection in one transaction |
//! | `services/search_expander_service.py:148-179` | `_mark_indexed`: read (`:151-159`), stamp (`:161-163`), delete ONLY `if prior_indexed is not None` (`:168-169`), post (`:173-177`) | [`repost_plan`], which produces exactly that sequence |
//! | `backend/schema.sql:368-399` | `data_graph` DDL (`:368`) and the external-content `data_graph_fts` (`:395-399`) | the column names of [`INSERT_ROW_SQL`], [`INDEXED_AT_SQL`] and [`CONFIRM_SQL`] |
//!
//! The seam is synchronous because its caller is (`crate::models::data_graph::GraphStore`), and
//! laravel-rust 0.2.0 has no synchronous query path: every method here is one
//! [`bridge::call_result`] hop onto the private runtime — the shape `services/http.rs` uses for the
//! `HttpFetch` seam, per-call budget included.
//!
//! # Divergences, each named again at its call site
//!
//! * **D-GS-1** — one connection per call. v1 takes `Database.conn()` per statement
//!   (`model.py:101`) and opens a *second* one for the transaction
//!   (`search_expander_service.py:145`); here a method checks one `AnyConnection` out and finishes
//!   inside that single hop, so no statement of one call is served by a different connection than
//!   its neighbours.
//! * **D-GS-2** — pinned SQL, and a config that does not match it is refused. v1 spells tables and
//!   columns into f-strings from `SearchConfig` (`search_expander_service.py:162`, `:170-177`), so
//!   a config naming another table really queries that table. Here the SQL text is the constants of
//!   `models/data_graph.rs`, which name `data_graph` and `data_graph_fts` literally, so [`pinned`]
//!   refuses a config describing anything else rather than running pinned text against a target it
//!   was not written for.
//! * **D-GS-3** — the double-delete guard lives inside this module. v1's `_delete_fts`
//!   (`:181-199`) is unguarded because its only caller checks `prior_indexed is not None` first
//!   (`:168-169`); a second `'delete'` command for a rowid with no posting corrupts an
//!   external-content FTS5 table — `database disk image is malformed`, measured at
//!   `fts_delete_values2.py` A35, same shape at A18. Here [`GraphRows::unpost`] is reachable on its
//!   own, so the guard travels with the statement: read `indexed_at`, issue nothing when there is
//!   no posting. [`GraphRows::repost`] ANDs the caller's `drop_prior` with what the row itself
//!   says, so a flag set on hope cannot reach SQLite.
//! * **D-GS-4** — `confirm` names five columns, not all sixteen. v1's `Model.save` UPDATEs every
//!   field `self.__dict__` carries (`model.py:90-95` picks them, `:113-118` writes them), but [`GraphRow`] is a
//!   fourteen-column projection of a seventeen-column table: `salience_score`, `valid_from` and
//!   `valid_to` are in the table and not in the projection (`models/data_graph.rs:351-382`).
//!   Writing the whole row from a projection would NULL those three, so only what `reinforce` moves
//!   is written — and no other column can differ from the row as it was read.
//! * **D-GS-5** — a failed leg is an error, not a log line. v1 swallows FTS failures: the post is
//!   wrapped in `try` (`:173-179`) and so is the delete pair (`:188-199`), which can leave
//!   `indexed_at` stamped on a row with no posting. The seam returns `Result<(), String>`, so here
//!   the failure ends the call — and inside `repost` it ends the transaction, so `indexed_at` keeps
//!   the value it had. The one place v1's swallow is kept is the delete pair: a `'delete'` command
//!   that fails and a `DELETE` fallback that succeeds has left the index clean, which is v1's
//!   condition for carrying on (`:195-197`).
//! * **D-GS-6** — a row that is gone answers as an empty success, because that is what v1's early
//!   return does (`:156-157`). It also closes the hole D-GS-3 cannot: with no base row there is no
//!   `indexed_at` proving a posting, and an unguarded `'delete'` is the corruption.
//! * **D-GS-7** — `fts` receives terms, not a query. v1 sanitises inside the model
//!   (`data_graph.py:99-101`: non-`\w\s` to spaces, then `"word"*` joined by ` OR `) and returns
//!   `[]` before touching SQLite when nothing survives (`:102-103`). That work is `fts_terms` in
//!   `models/data_graph.rs`; the statement is bound verbatim here, and a caller that got `None` from
//!   the builder must not arrive at all.
//! * **D-GS-8** — `at` is bound rather than taken from SQL's clock. v1 stamps with
//!   `datetime('now')` (`:162`); the pinned [`MARK_INDEXED_SQL`] takes a parameter, so one instant
//!   covers the row. The constant's own doc records that choice; it is listed here because it is
//!   visible in the text this module sends.

use std::sync::Arc;
use std::time::Duration;

use laravel::db::{self, AnyConnection, AnyQuery, AnyRow, Value};
use laravel::time::Timestamp;

use super::bridge;
use crate::models::data_graph::{
    ACTIVE_BY_KEY_SQL, DATA_GRAPH_SEARCH, FTS_DELETE_SQL, FTS_FALLBACK_SQL, FTS_POST_SQL,
    FTS_SEARCH_SQL, GraphDraft, GraphRow, GraphRows, LIVE_SQL, MARK_INDEXED_SQL, SearchConfig,
};

/// The columns v1's insert names, which for a stored contact is exactly what [`GraphDraft`] carries
/// (`contact.py:45-48`, read through `model.py:90-95`, which keeps only the names present in
/// `self.__dict__`, and the insert at `:105-112` that writes them).
///
/// Nothing else is named, so the other eleven columns take their `DEFAULT`s: storage 0.5, retrieval
/// 1.0, salience 0.0, evidence 1, active 1, the rest NULL (`backend/schema.sql:368-399`, ported at
/// `database/migrations/2026_12_02_000400_create_memory_tables.rs:16-38`). Those defaults are the
/// numbers v1's own class attributes carry, so the stored row is the same row.
const INSERT_ROW_SQL: &str = "INSERT INTO data_graph (kind, key, value, source, first_seen_at, \
                               last_confirmed_at) VALUES (?, ?, ?, ?, ?, ?)";

/// The guard read: v1's `SELECT {fts_columns}, {indexed_column} FROM {base_table} WHERE rowid = ?`
/// (`search_expander_service.py:151-155`), narrowed to the one column this module decides from.
///
/// v1 also reads the posting values, because its statements are built out of that row. Here the
/// caller supplies them, and reading them again would be a bug of its own: `repost` stamps first,
/// so a value read after the stamp is the row's NEW text while the index still holds the old one
/// (`:158-169` reads `fts_vals` as it was before the stamp).
///
/// It reads the BASE table and never `data_graph_fts`, because an external-content FTS5 table
/// answers `SELECT rowid` for every base row whether or not it was ever posted
/// (`_fts_delete.py:3`, and the probe note on [`GraphRows::unpost`]). `indexed_at` is the only
/// evidence of a posting this side of a `MATCH`.
const INDEXED_AT_SQL: &str = "SELECT indexed_at FROM data_graph WHERE rowid = ?";

/// `confirm`: the five columns `reinforce` writes (`data_graph.py:136-144`), keyed on `id` as v1's
/// UPDATE is (`model.py:118`). See D-GS-4 for the eleven it does not name.
const CONFIRM_SQL: &str = "UPDATE data_graph SET storage_strength = ?, retrieval_weight = ?, \
                           evidence_count = ?, last_confirmed_at = ?, last_accessed_at = ? \
                           WHERE id = ?";

/// Values per posting: `data_graph_fts` has three columns (`backend/schema.sql:395-399`), and both
/// [`FTS_POST_SQL`] and [`FTS_DELETE_SQL`] bind them positionally (`models/data_graph.rs:254-266`),
/// so a list of any other length would put a value in the wrong column rather than failing.
const POSTING_WIDTH: usize = 3;

/// A read: one statement, one round trip.
///
/// `config/database.rs:23` puts `busy_timeout=5000` on every SQLite URL this crate builds, so a
/// statement may legitimately sit inside SQLite for five seconds before it is allowed to fail. A
/// budget shorter than that reports a wedge where there is only contention.
const READ: Duration = Duration::from_secs(8);

/// A single write, the statement most exposed to that same `busy_timeout`.
const WRITE: Duration = Duration::from_secs(10);

/// `repost`: the guard read plus three statements on one connection, holding one transaction's
/// write lock across the whole sequence.
const REPOST: Duration = Duration::from_secs(15);

/// Where a store finds its SQLite.
///
/// One method, because that is all this module asks of the framework: the connection is laravel's,
/// so no pool, dialect or transaction handling is reimplemented here. Production resolves the
/// default connection (`db::default_connection`, `laravel-rust-database-0.2.0/src/db.rs:806`),
/// which is the one `#[model]` uses, so this store and the models read and write one database.
///
/// Implementations are called from inside a bridged future: `db::default_connection` is synchronous
/// but resolves through the ambient [`laravel::Context`], and [`bridge::call`] captures the
/// caller's context on the calling thread and installs it on the worker before the future runs.
trait Connections: Send + Sync {
    /// # Errors
    ///
    /// Returns an error when no database connection is configured.
    fn connection(&self) -> laravel::Result<AnyConnection>;
}

/// The production provider: whatever `config/database.php`'s Rust counterpart booted.
struct Registry;

impl Connections for Registry {
    fn connection(&self) -> laravel::Result<AnyConnection> {
        db::default_connection()
    }
}

/// The production [`GraphRows`].
///
/// Stateless apart from the connection provider, so one value is shared as an `Arc<dyn GraphRows>`
/// by every capability — which is how v1 shares this behaviour too, as `@classmethod`s over one
/// module-level connection (`data_graph.py:93-119`).
#[derive(Clone)]
pub struct SqliteGraphRows {
    connections: Arc<dyn Connections>,
}

impl SqliteGraphRows {
    /// A store over the configured database.
    #[must_use]
    pub fn new() -> Self {
        Self {
            connections: Arc::new(Registry),
        }
    }
}

impl Default for SqliteGraphRows {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphRows for SqliteGraphRows {
    fn active_by_key(&self, kind: &str, key: &str) -> Result<Option<GraphRow>, String> {
        let kind = kind.to_owned();
        let key = key.to_owned();
        // `ACTIVE_BY_KEY_SQL` carries v1's `LIMIT 1` — `Query.first()` is `LIMIT 1` over rowid
        // order (`query.py:180-193`), and the read itself is `exact_key.py:26-31` — so the row it answers with is the OLDEST
        // active one for that key, which is the whole flip-flop story.
        bridge::call_result(
            read(
                Arc::clone(&self.connections),
                ACTIVE_BY_KEY_SQL,
                vec![kind.into(), key.into()],
            ),
            READ,
        )
        .map_err(|error| error.to_string())
        .map(|mut rows| rows.pop())
    }

    fn live(&self, kind: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
        let kind = kind.to_owned();
        bridge::call_result(
            read(
                Arc::clone(&self.connections),
                LIVE_SQL,
                vec![kind.into(), limit.into()],
            ),
            READ,
        )
        .map_err(|error| error.to_string())
    }

    fn fts(&self, kind: &str, terms: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
        let kind = kind.to_owned();
        let terms = terms.to_owned();
        // Bind order is placeholder order in the pinned text: `MATCH ?`, `d.kind = ?`, `LIMIT ?`
        // (`data_graph.py:110-112`). D-GS-7: `terms` arrives already built by `fts_terms`.
        bridge::call_result(
            read(
                Arc::clone(&self.connections),
                FTS_SEARCH_SQL,
                vec![terms.into(), kind.into(), limit.into()],
            ),
            READ,
        )
        .map_err(|error| error.to_string())
    }

    fn insert(&self, draft: &GraphDraft) -> Result<i64, String> {
        let draft = draft.clone();
        bridge::call_result(insert(Arc::clone(&self.connections), draft), WRITE)
            .map_err(|error| error.to_string())
    }

    fn confirm(&self, row: &GraphRow) -> Result<(), String> {
        let row = row.clone();
        // D-GS-4. `reinforce_at` (`models/data_graph.rs:647-655`) has already recomputed these on
        // the caller's copy. No posting follows: v1's `_sync_search_index` runs only `if is_insert`
        // (`data_graph.py:66-68`), and a reinforce touches no indexed column.
        bridge::call_result(
            write(
                Arc::clone(&self.connections),
                CONFIRM_SQL,
                vec![
                    row.storage_strength.into(),
                    row.retrieval_weight.into(),
                    row.evidence_count.into(),
                    row.last_confirmed_at.into(),
                    row.last_accessed_at.into(),
                    row.id.into(),
                ],
            ),
            WRITE,
        )
        .map_err(|error| error.to_string())
    }

    fn stamp(&self, rowid: i64, at: Timestamp) -> Result<(), String> {
        // v1's first statement of `_mark_indexed` (`search_expander_service.py:161-163`) with the
        // caller's instant instead of SQL's clock (D-GS-8). Bind order is `SET indexed_at` then
        // `WHERE rowid`.
        bridge::call_result(
            write(
                Arc::clone(&self.connections),
                MARK_INDEXED_SQL,
                vec![at.into(), rowid.into()],
            ),
            WRITE,
        )
        .map_err(|error| error.to_string())
    }

    fn post(&self, rowid: i64, config: &SearchConfig, values: &[String]) -> Result<(), String> {
        let config = config.clone();
        let values = values.to_vec();
        let connections = Arc::clone(&self.connections);
        // One statement, one round trip, as v1's is (`search_expander_service.py:174-177`): the
        // last leg of `repost`, for a caller that knows the stamp and the old posting are dealt with
        // elsewhere.
        bridge::call_result(
            async move {
                let bound = posting(&config, rowid, &values)?;
                write(connections, FTS_POST_SQL, bound).await
            },
            WRITE,
        )
        .map_err(|error| error.to_string())
    }

    fn unpost(&self, rowid: i64, config: &SearchConfig, values: &[String]) -> Result<(), String> {
        let config = config.clone();
        let values = values.to_vec();
        let connections = Arc::clone(&self.connections);
        // D-GS-3: the guard is issued here rather than trusted from the caller, because this method
        // can be reached by one who did not check, and the damage a second `'delete'` command does
        // is permanent.
        bridge::call_result(
            async move {
                let connection = connections.connection()?;
                unpost_on(&connection, &config, rowid, &values).await
            },
            WRITE,
        )
        .map_err(|error| error.to_string())
    }

    /// v1's whole unit — `with Database.transaction() as conn: self._mark_indexed(conn, rowid,
    /// config)` (`search_expander_service.py:145-146`) and the three statements inside it
    /// (`:161-177`) — overridden so all of it runs on ONE connection inside ONE transaction.
    ///
    /// The trait's default is honest for an in-memory fake and impossible for SQLite: it issues
    /// `stamp`, `unpost` and `post` as three autocommit statements on three separate connections, so
    /// a crash between the delete and the post leaves the row stamped as indexed with no posting
    /// (D-GS-3's precondition, broken), and a failed post leaves the stamp behind (D-GS-5). Here the
    /// guard read, the stamp, the delete and the post share one transaction that either holds all of
    /// them or none.
    ///
    /// The guard is read BEFORE the stamp and inside the transaction, which is where v1 reads it too
    /// (`:148-159`): `MARK_INDEXED_SQL` is what makes `indexed_at` non-NULL, so a read after it would
    /// answer "posted" for a row that never was, and the delete that follows would corrupt the
    /// table. `drop_prior` is ANDed with that evidence, never taken on faith.
    fn repost(
        &self,
        rowid: i64,
        config: &SearchConfig,
        values: &[String],
        drop_prior: bool,
        at: Timestamp,
    ) -> Result<(), String> {
        let config = config.clone();
        let values = values.to_vec();
        let connections = Arc::clone(&self.connections);
        bridge::call_result(
            async move {
                let connection = connections.connection()?;
                repost_on(&connection, &config, rowid, &values, drop_prior, at).await
            },
            REPOST,
        )
        .map_err(|error| error.to_string())
    }
}

/// One pinned statement with its values, in the order `bind` must see them.
///
/// A plan is a value, so the sequence v1 hard-codes as three `conn.execute` calls (`:161-177`) can
/// be asserted without a database in the way.
#[derive(Debug, PartialEq)]
struct Step {
    sql: &'static str,
    bound: Vec<Value<'static>>,
}

/// `data_graph`'s posting sequence for one row: the stamp, the previous posting only when there is
/// one to drop, then the new posting — v1's order (`:161-177`).
///
/// **The invariant this leans on**: one `values` list feeds BOTH the delete and the post, exactly as
/// v1 does — it reads `fts_vals` from the base row (`search_expander_service.py:152-158`) and uses it
/// at `:169` and `:172-177`. That is only safe because a posted row's three indexed columns never
/// move afterwards: `store` supersedes a contradicting value with a NEW row rather than editing the
/// old one (`contact.py:49-52`, `exact_key.py:44-52`), and nothing in this module writes `key`,
/// `value` or `kind` after the insert — `CONFIRM_SQL` touches five other columns, `MARK_INDEXED_SQL`
/// one. Measured what breaks that: post a row, `UPDATE data_graph SET value` by hand, then repost
/// with the row's new values. The `'delete'` command is then told terms the index never held, it
/// ANSWERS `Ok`, and the very next `MATCH` fails with `database disk image is malformed`. A verb
/// that mutates an indexed column would have to pass the old values for the delete and the new ones
/// for the post. v2 keeps v1's one-list shape on purpose, so this invariant is the only thing
/// holding it up: anything that later wants in-place edits must take TWO lists, the old posting's
/// values for the delete and the new ones for the post, and that is a change to the trait, not to
/// this function.
///
/// `posted` is the guard read's three-state answer: `None` when the row is gone (D-GS-6),
/// `Some(None)` when it exists and was never posted, `Some(Some(at))` when it is posted. The delete
/// needs BOTH that evidence and the caller's `drop_prior` (D-GS-3).
fn repost_plan(
    config: &SearchConfig,
    rowid: i64,
    values: &[String],
    posted: Option<Option<Timestamp>>,
    drop_prior: bool,
    at: Timestamp,
) -> Result<Vec<Step>, laravel::Error> {
    if posted.is_none() {
        return Ok(Vec::new());
    }
    pinned(config)?;
    let bound = posting(config, rowid, values)?;
    let prior = posted.flatten();

    let mut steps = vec![Step {
        sql: MARK_INDEXED_SQL,
        bound: vec![at.into(), rowid.into()],
    }];
    if drop_prior && prior.is_some() {
        steps.push(Step {
            sql: FTS_DELETE_SQL,
            bound: bound.clone(),
        });
    }
    steps.push(Step {
        sql: FTS_POST_SQL,
        bound,
    });
    Ok(steps)
}

/// The two delete texts, in the order v1 tries them: the external-content `'delete'` command
/// (`:190-193`, `_fts_delete.py:29-34`) and only then the plain `DELETE` for a table that is not
/// external-content (`:197`, `_fts_delete.py:37`).
fn deletion() -> [&'static str; 2] {
    [FTS_DELETE_SQL, FTS_FALLBACK_SQL]
}

/// Bind the rowid ahead of the posting values.
///
/// `FTS_POST_SQL` is `(rowid, key, value, kind)` and `FTS_DELETE_SQL` is
/// `('delete', rowid, key, value, kind)`, both positional (`models/data_graph.rs:254-266`), and
/// `values` arrives in `config.fts_columns` order from `GraphDraft::posting_values`
/// (`models/data_graph.rs:663-666`), which is v1's `fts_values` comprehension — including its
/// `or ''`, which turns a NULL column into an empty posting (`search_expander_service.py:172`).
/// D-GS-2.
fn posting(
    config: &SearchConfig,
    rowid: i64,
    values: &[String],
) -> Result<Vec<Value<'static>>, laravel::Error> {
    pinned(config)?;
    if values.len() != POSTING_WIDTH || config.fts_columns.len() != POSTING_WIDTH {
        return Err(laravel::Error::msg(format!(
            "data_graph: a posting binds {POSTING_WIDTH} values in column order, not {}",
            values.len()
        )));
    }
    let mut bound = Vec::with_capacity(POSTING_WIDTH + 1);
    bound.push(rowid.into());
    bound.extend(values.iter().map(|value| value.clone().into()));
    Ok(bound)
}

/// D-GS-2: the pinned text names `data_graph`, `data_graph_fts`, `indexed_at` and the three FTS
/// columns in that order, so only a config describing that same table can be served by it.
fn pinned(config: &SearchConfig) -> Result<(), laravel::Error> {
    if config.base_table != DATA_GRAPH_SEARCH.base_table
        || config.fts_table != DATA_GRAPH_SEARCH.fts_table
        || config.indexed_column != DATA_GRAPH_SEARCH.indexed_column
        || config.fts_columns != DATA_GRAPH_SEARCH.fts_columns
    {
        return Err(laravel::Error::msg(format!(
            "data_graph: this seam is pinned to {} and {}, not {} and {}",
            DATA_GRAPH_SEARCH.base_table,
            DATA_GRAPH_SEARCH.fts_table,
            config.base_table,
            config.fts_table,
        )));
    }
    Ok(())
}

/// Read one row's `indexed_at` from the base table, keeping "no such row" apart from "never
/// posted" — the two v1 separates at `:156-159`, and that no query of the FTS table can separate
/// because an external-content index reads through to the base table (`_fts_delete.py:3`).
async fn posted_at(
    connection: &AnyConnection,
    rowid: i64,
) -> Result<Option<Option<Timestamp>>, laravel::Error> {
    let row = connection
        .query(INDEXED_AT_SQL)
        .bind(rowid)
        .select_one()
        .await
        .map_err(|error| failure(INDEXED_AT_SQL, &error))?;
    // `Option<T>` decodes SQL NULL as `None` (`db/neutral/row.rs:728-736`).
    row.map(|row| row.try_get("indexed_at")).transpose()
}

/// Rows from a pinned read, each mapped by [`project`].
async fn read(
    connections: Arc<dyn Connections>,
    sql: &'static str,
    bound: Vec<Value<'static>>,
) -> Result<Vec<GraphRow>, laravel::Error> {
    read_on(&connections.connection()?, sql, bound).await
}

/// [`read`] against a connection the caller already holds.
///
/// Every verb has one of these, because a connection can only be held by somebody who means to
/// share it: [`GraphRows::repost`] passes the one it opened its transaction on, and the `sqlite`
/// test module below passes the one the application scope owns. That is what lets the pinned SQL
/// be issued against real SQLite at all — see the module note on why a bridged call cannot be.
async fn read_on(
    connection: &AnyConnection,
    sql: &'static str,
    bound: Vec<Value<'static>>,
) -> Result<Vec<GraphRow>, laravel::Error> {
    let rows = attach(connection.query(sql), bound)
        .select()
        .await
        .map_err(|error| failure(sql, &error))?;
    rows.iter().map(project).collect()
}

/// A pinned write, answered by nothing but its success. v1 reads no answer from these either
/// (`model.py:113-118`, `search_expander_service.py:162-164`).
async fn write(
    connections: Arc<dyn Connections>,
    sql: &'static str,
    bound: Vec<Value<'static>>,
) -> Result<(), laravel::Error> {
    write_on(&connections.connection()?, sql, bound).await
}

/// [`write`] against a connection the caller already holds. See [`read_on`].
async fn write_on(
    connection: &AnyConnection,
    sql: &'static str,
    bound: Vec<Value<'static>>,
) -> Result<(), laravel::Error> {
    attach(connection.query(sql), bound)
        .statement()
        .await
        .map_err(|error| failure(sql, &error))?;
    Ok(())
}

/// v1 `Model.save()`'s insert of a row that had no id, answered by the new rowid —
/// `cursor.lastrowid` (`model.py:105-112`).
async fn insert(
    connections: Arc<dyn Connections>,
    draft: GraphDraft,
) -> Result<i64, laravel::Error> {
    insert_on(&connections.connection()?, draft).await
}

/// [`insert`] against a connection the caller already holds. See [`read_on`].
async fn insert_on(connection: &AnyConnection, draft: GraphDraft) -> Result<i64, laravel::Error> {
    let result = attach(connection.query(INSERT_ROW_SQL), draft_binds(draft))
        .insert()
        .await
        .map_err(|error| failure(INSERT_ROW_SQL, &error))?;
    // It posts nothing, in either direction: v1's `save()` hands the rowid to a queue
    // (`data_graph.py:66-68`) and the worker writes the other three statements in another unit
    // (`search_expander_service.py:145-177`), which is [`GraphRows::repost`] here.
    let rowid = result
        .last_insert_id()
        .map_err(|error| failure(INSERT_ROW_SQL, &error))?;
    rowid.ok_or_else(|| laravel::Error::msg("data_graph: the insert answered no rowid"))
}

/// The six values [`INSERT_ROW_SQL`] binds, in its placeholder order: kind, key, value, source,
/// first seen, last confirmed. v1 builds the same pair of lists out of `self.__dict__` and hands
/// them to `connection.execute` (`model.py:101-110`).
fn draft_binds(draft: GraphDraft) -> Vec<Value<'static>> {
    let GraphDraft {
        kind,
        key,
        value,
        source,
        first_seen_at,
        last_confirmed_at,
    } = draft;
    vec![
        kind.into(),
        key.into(),
        value.into(),
        source.into(),
        first_seen_at.into(),
        last_confirmed_at.into(),
    ]
}

/// A row as the seam sees it: fourteen named columns.
///
/// Everything is read BY NAME, because `SELECT *` on `data_graph` answers with seventeen —
/// `salience_score`, `valid_from` and `valid_to` are in the table and not in a [`GraphRow`]
/// (`database/migrations/2026_12_02_000400_create_memory_tables.rs:16-38`) — so a positional read
/// past column five would land on the wrong value.
fn project(row: &AnyRow) -> Result<GraphRow, laravel::Error> {
    Ok(GraphRow {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        key: row.try_get("key")?,
        value: row.try_get("value")?,
        storage_strength: row.try_get("storage_strength")?,
        retrieval_weight: row.try_get("retrieval_weight")?,
        evidence_count: row.try_get("evidence_count")?,
        first_seen_at: row.try_get("first_seen_at")?,
        last_confirmed_at: row.try_get("last_confirmed_at")?,
        last_accessed_at: row.try_get("last_accessed_at")?,
        source: row.try_get("source")?,
        deleted_at: row.try_get("deleted_at")?,
        // An INTEGER column read as a `bool`: sqlx decodes SQLite's 0 and 1 (`db/neutral/row.rs:457`
        // and `native!(bool, …)`), which is the same value v1 tests with `active = 1`
        // (`data_graph.py:95`).
        active: row.try_get("active")?,
        indexed_at: row.try_get("indexed_at")?,
    })
}

/// Attach every value to a statement, in order.
///
/// One at a time because `AnyQuery::bind` takes the query by value (`laravel-rust-database-0.2.0/
/// src/db/neutral/query.rs:182`) and has no bulk form; `bind` encodes immediately, so nothing here
/// keeps borrowing the values. An absent column goes in as `None::<String>`, which is the
/// `Value::Text(None)` a bound NULL reaches SQLite as — v1's `None` arrives the same way
/// (`models/model.py:105-112`).
fn attach<'q>(query: AnyQuery<'q>, bound: Vec<Value<'static>>) -> AnyQuery<'q> {
    bound
        .into_iter()
        .fold(query, |query, value| query.bind(value))
}

/// A database failure in the shape the seam asks of it: which pinned statement, and what the
/// database said.
fn failure(sql: &'static str, error: &dyn std::fmt::Display) -> laravel::Error {
    laravel::Error::msg(format!("data_graph: `{sql}` failed: {error}"))
}

/// [`GraphRows::unpost`]'s statements, on a connection the caller holds. See [`read_on`] for why
/// this half exists.
async fn unpost_on(
    connection: &AnyConnection,
    config: &SearchConfig,
    rowid: i64,
    values: &[String],
) -> Result<(), laravel::Error> {
    if posted_at(connection, rowid).await?.flatten().is_none() {
        return Ok(());
    }
    let bound = posting(config, rowid, values)?;
    let [command, fallback] = deletion();
    // v1's pair (`:188-199`, `_fts_delete.py:26-39`): the external-content command, and
    // only if it fails the plain `DELETE` a non-external-content table needs.
    match attach(connection.query(command), bound).statement().await {
        Ok(_) => Ok(()),
        Err(_) => connection
            .query(fallback)
            .bind(rowid)
            .statement()
            .await
            .map(|_| ())
            .map_err(|again| failure(fallback, &again)),
    }
}

/// [`GraphRows::repost`]'s transaction, on a connection the caller holds. See [`read_on`].
async fn repost_on(
    connection: &AnyConnection,
    config: &SearchConfig,
    rowid: i64,
    values: &[String],
    drop_prior: bool,
    at: Timestamp,
) -> Result<(), laravel::Error> {
    connection
        .transaction(async |tx| {
            let posted = tx
                .query(INDEXED_AT_SQL)
                .bind(rowid)
                .select_one()
                .await
                .map_err(|error| failure(INDEXED_AT_SQL, &error))?;
            let steps = repost_plan(
                config,
                rowid,
                values,
                posted.map(|row| row.try_get("indexed_at")).transpose()?,
                drop_prior,
                at,
            )?;
            let [command, fallback] = deletion();
            for step in steps {
                let outcome = attach(tx.query(step.sql), step.bound).statement().await;
                if let Err(error) = outcome {
                    if step.sql != command {
                        return Err(failure(step.sql, &error));
                    }
                    // v1's `except`: a table that is not external-content takes a plain
                    // `DELETE` instead, and a fallback that works is not an error
                    // (`:195-197`). The command's own failure is dropped as v1 drops it;
                    // only a fallback that ALSO fails ends this call (D-GS-5, where v1
                    // merely warns, `:198-199`).
                    tx.query(fallback)
                        .bind(rowid)
                        .statement()
                        .await
                        .map_err(|again| failure(fallback, &again))?;
                }
            }
            Ok(())
        })
        .await
        .map_err(|error| failure("the repost transaction", &error))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every fixture stamps, so a plan can be compared against it exactly.
    fn at() -> Timestamp {
        Timestamp::from_second(1_796_896_800).expect("2026-12-10T10:00:00Z")
    }

    /// A row as the seam reads it, with nothing defaulted: every column a statement could name.
    fn row() -> GraphRow {
        GraphRow {
            id: 41,
            kind: "contact".to_owned(),
            key: "ann@example.com".to_owned(),
            value: Some("Ann Grech".to_owned()),
            storage_strength: 0.5,
            retrieval_weight: 1.0,
            evidence_count: 3,
            first_seen_at: at(),
            last_confirmed_at: at(),
            last_accessed_at: None,
            source: Some("vcard".to_owned()),
            deleted_at: None,
            active: true,
            indexed_at: Some(at()),
        }
    }

    /// A draft with both optional columns empty, which is the case that must bind NULL rather than
    /// an empty string.
    fn draft() -> GraphDraft {
        GraphDraft {
            kind: "contact".to_owned(),
            key: "ann@example.com".to_owned(),
            value: None,
            source: None,
            first_seen_at: at(),
            last_confirmed_at: at(),
        }
    }

    /// The three values `GraphDraft::posting_values` yields for `DATA_GRAPH_SEARCH`: the FTS
    /// columns in `config.fts_columns` order, which is key, value, kind
    /// (`models/data_graph.rs:162`, `search_expander_service.py:172`).
    fn posting_values() -> Vec<String> {
        vec![
            "ann@example.com".to_owned(),
            "Ann Grech".to_owned(),
            "contact".to_owned(),
        ]
    }

    /// A provider that never reaches SQLite, so the paths that fail before a statement exist.
    /// A store over a provider of the test's choosing.
    ///
    /// It builds the struct directly rather than through a production constructor because the
    /// field is private and only this module needs to set it: registration wants
    /// [`SqliteGraphRows::new`], and the sole other reason to hand over a connection provider is
    /// to exercise the paths that never reach SQLite (D-GS-10).
    fn over(connections: Arc<dyn Connections>) -> SqliteGraphRows {
        SqliteGraphRows { connections }
    }

    struct Unreachable;

    impl Connections for Unreachable {
        fn connection(&self) -> laravel::Result<AnyConnection> {
            Err(laravel::Error::msg("no database is open in this test"))
        }
    }

    #[test]
    fn the_plan_is_v1_s_stamp_then_delete_then_post() {
        let steps = repost_plan(
            &DATA_GRAPH_SEARCH,
            41,
            &posting_values(),
            Some(Some(at())),
            true,
            at(),
        )
        .expect("a pinned config plans without a database");
        assert_eq!(
            steps,
            vec![
                Step {
                    sql: MARK_INDEXED_SQL,
                    bound: vec![at().into(), 41i64.into()],
                },
                Step {
                    sql: FTS_DELETE_SQL,
                    bound: vec![
                        41i64.into(),
                        "ann@example.com".to_owned().into(),
                        "Ann Grech".to_owned().into(),
                        "contact".to_owned().into(),
                    ],
                },
                Step {
                    sql: FTS_POST_SQL,
                    bound: vec![
                        41i64.into(),
                        "ann@example.com".to_owned().into(),
                        "Ann Grech".to_owned().into(),
                        "contact".to_owned().into(),
                    ],
                },
            ],
            "{steps:?}"
        );
    }

    #[test]
    fn a_row_that_was_never_posted_is_never_sent_a_delete_command() {
        // `fts_delete_values2.py` A35: a second `'delete'` for one rowid corrupts the table. v1
        // guards it at `search_expander_service.py:168-169`; the same guard has to hold here even
        // when the caller's `drop_prior` says otherwise, because a row that has never been posted
        // has nothing to delete.
        let steps = repost_plan(
            &DATA_GRAPH_SEARCH,
            41,
            &posting_values(),
            Some(None),
            true,
            at(),
        )
        .expect("a pinned config plans without a database");
        assert_eq!(
            steps.iter().map(|step| step.sql).collect::<Vec<_>>(),
            vec![MARK_INDEXED_SQL, FTS_POST_SQL]
        );
    }

    #[test]
    fn drop_prior_false_keeps_an_existing_posting_whole() {
        // The other half of the same conjunction: the row IS posted, and the caller says do not
        // drop it (`save_posted` passes false for a fresh rowid, `models/data_graph.rs:620-634`).
        let steps = repost_plan(
            &DATA_GRAPH_SEARCH,
            41,
            &posting_values(),
            Some(Some(at())),
            false,
            at(),
        )
        .expect("a pinned config plans without a database");
        assert_eq!(
            steps.iter().map(|step| step.sql).collect::<Vec<_>>(),
            vec![MARK_INDEXED_SQL, FTS_POST_SQL]
        );
    }

    #[test]
    fn a_row_that_is_gone_plans_nothing_at_all() {
        // D-GS-6, v1's early return at `search_expander_service.py:156-157`. No stamp either:
        // writing `indexed_at` on a row that is not there would be the row that follows it.
        let steps = repost_plan(&DATA_GRAPH_SEARCH, 41, &posting_values(), None, true, at())
            .expect("a gone row is an empty success, not an error");
        assert!(steps.is_empty(), "{steps:?}");
    }

    #[test]
    fn the_delete_command_is_always_tried_before_the_plain_fallback() {
        // `_fts_delete.py:26-39`: the `'delete'` command first, and the plain `DELETE` only from
        // its `except`. On an external-content table that fallback is the wrong tool, which is why
        // it is never the first statement.
        assert_eq!(deletion(), [FTS_DELETE_SQL, FTS_FALLBACK_SQL]);
    }

    #[test]
    fn a_posting_binds_the_rowid_ahead_of_the_three_columns_in_order() {
        let bound = posting(&DATA_GRAPH_SEARCH, 41, &posting_values())
            .expect("three values in the pinned order bind without a database");
        assert_eq!(
            bound,
            vec![
                41i64.into(),
                "ann@example.com".to_owned().into(),
                "Ann Grech".to_owned().into(),
                "contact".to_owned().into(),
            ]
        );
    }

    #[test]
    fn a_value_list_of_any_other_length_is_refused() {
        // Both statements bind positionally (`models/data_graph.rs:254-266`), so a short list
        // would put the kind in the value column rather than failing.
        let short = vec!["ann@example.com".to_owned(), "Ann".to_owned()];
        let reason =
            posting(&DATA_GRAPH_SEARCH, 41, &short).expect_err("a two-value posting must not bind");
        assert!(reason.to_string().contains("not 2"), "{reason}");
    }

    #[test]
    fn a_config_for_another_table_is_refused_rather_than_queried() {
        // D-GS-2: the SQL text is pinned to `data_graph`, so a config describing another table
        // cannot be served by it — and must not be served by it silently.
        let elsewhere = SearchConfig {
            fts_table: "messages_fts",
            ..DATA_GRAPH_SEARCH.clone()
        };
        let reason =
            posting(&elsewhere, 41, &posting_values()).expect_err("a foreign config must not bind");
        assert!(reason.to_string().contains("messages_fts"), "{reason}");
    }

    #[test]
    fn an_empty_value_column_binds_as_null_and_an_empty_posting_as_a_string() {
        // Two different rules, both v1's: `Model.save` binds a `None` field as NULL
        // (`model.py:105-112`), while `fts_values = [v or '' …]` posts an empty string for one
        // (`search_expander_service.py:172`), and `GraphDraft::posting_values` has already applied
        // the second by the time this module sees the list.
        let absent: Value<'static> = None::<String>.into();
        assert_eq!(absent, None::<String>.into());
        assert_eq!(
            draft_binds(draft())[2],
            None::<String>.into(),
            "a draft with no value inserts NULL, not ''"
        );
        let empties = vec!["k".to_owned(), String::new(), "contact".to_owned()];
        assert_eq!(
            posting(&DATA_GRAPH_SEARCH, 41, &empties)
                .expect("an empty posting value is still three values")[2],
            String::new().into(),
            "the empty string arrives already rendered by posting_values, and stays"
        );
    }

    #[test]
    fn a_limit_is_bound_as_a_count_and_never_as_text() {
        // SQLite's `LIMIT ?` reads an INTEGER. A `"25"` would be coerced, and v1 never gives it a
        // string at all (`data_graph.py:111` binds `k`, an int).
        let count: Value<'static> = 25usize.into();
        let text: Value<'static> = "25".to_owned().into();
        assert_ne!(
            count, text,
            "a LIMIT takes an integer, not its text spelling"
        );
        assert_eq!(count, 25usize.into());
    }

    #[test]
    fn the_insert_names_the_six_draft_columns_and_touches_no_index() {
        // Trap three, spelled in the SQL: `insert` answers a rowid and posts nothing
        // (`data_graph.py:66-68` hands that to another unit).
        assert_eq!(INSERT_ROW_SQL.matches('?').count(), 6);
        assert_eq!(draft_binds(draft()).len(), 6);
        assert!(
            !INSERT_ROW_SQL.contains("indexed_at") && !INSERT_ROW_SQL.contains("data_graph_fts"),
            "{INSERT_ROW_SQL}"
        );
        assert_eq!(
            draft_binds(draft()),
            vec![
                "contact".to_owned().into(),
                "ann@example.com".to_owned().into(),
                None::<String>.into(),
                None::<String>.into(),
                at().into(),
                at().into(),
            ]
        );
    }

    #[test]
    fn confirm_writes_only_what_a_projection_can_speak_for() {
        // D-GS-4: `salience_score`, `valid_from` and `valid_to` are in the table and not in a
        // `GraphRow`, so naming them here would NULL them; `indexed_at` is not reinforced
        // (`data_graph.py:66-68`).
        for column in ["salience_score", "valid_from", "valid_to", "indexed_at"] {
            assert!(
                !CONFIRM_SQL.contains(column),
                "confirm must not write {column}: {CONFIRM_SQL}"
            );
        }
        for column in [
            "storage_strength",
            "retrieval_weight",
            "evidence_count",
            "last_confirmed_at",
            "last_accessed_at",
        ] {
            assert!(CONFIRM_SQL.contains(column), "confirm must write {column}");
        }
        assert_eq!(CONFIRM_SQL.matches('?').count(), 6, "{CONFIRM_SQL}");
    }

    #[test]
    fn the_guard_reads_the_base_table_because_an_fts_scan_reads_through() {
        // Trap two: `SELECT rowid FROM data_graph_fts` answers for every base row whether or not
        // it was ever posted, so it is no evidence of a posting. The guard must ask the base table
        // about `indexed_at`, which is what the worker wrote.
        assert!(
            !INDEXED_AT_SQL.contains("data_graph_fts"),
            "{INDEXED_AT_SQL}"
        );
        assert!(INDEXED_AT_SQL.contains("indexed_at"), "{INDEXED_AT_SQL}");
        assert!(INDEXED_AT_SQL.contains("WHERE rowid = ?"));
    }

    #[test]
    fn every_method_answers_with_an_error_when_no_connection_is_available() {
        // The seam's contract is `Result<_, String>`, so a missing database is a returned reason,
        // never a panic and never a silent empty answer, which would read as "no such row".
        let store = over(Arc::new(Unreachable));
        let draft = draft();
        let row = row();
        let config = DATA_GRAPH_SEARCH.clone();
        let values = posting_values();
        let attempts: [(&str, Result<(), String>); 9] = [
            (
                "active_by_key",
                store.active_by_key("contact", "k").map(|_| ()),
            ),
            ("live", store.live("contact", 10).map(|_| ())),
            ("fts", store.fts("contact", "\"ann\"*", 10).map(|_| ())),
            ("insert", store.insert(&draft).map(|_| ())),
            ("confirm", store.confirm(&row).map(|_| ())),
            ("stamp", store.stamp(41, at()).map(|_| ())),
            ("post", store.post(41, &config, &values).map(|_| ())),
            ("unpost", store.unpost(41, &config, &values).map(|_| ())),
            (
                "repost",
                store.repost(41, &config, &values, true, at()).map(|_| ()),
            ),
        ];
        for (method, outcome) in attempts {
            let reason = match outcome {
                Ok(()) => format!("{method} answered success with no database"),
                Err(reason) => reason,
            };
            assert!(reason.contains("no database is open"), "{method}: {reason}");
        }
    }

    #[test]
    fn no_budget_is_shorter_than_the_wal_busy_timeout() {
        // `config/database.rs:23` sets `busy_timeout=5000`, so a statement may sit inside SQLite
        // for five seconds before it is allowed to answer; a bridge that gave up sooner would
        // report a wedge where there is only contention.
        const BUSY: Duration = Duration::from_secs(5);
        assert!(READ > BUSY, "a read budget must outlast the busy timeout");
        assert!(WRITE > BUSY, "a write budget must outlast the busy timeout");
        assert!(REPOST > WRITE, "the transaction unit gets the most room");
    }
}

/// The pinned statements against a real SQLite, on a real `data_graph`.
///
/// These call the `*_on` helpers on the application thread rather than reaching a verb through
/// [`GraphRows`], and that is not a shortcut around the awkward part — it is the only way a
/// database can be proved here at all. `testing::create()` refreshes an in-memory SQLite, and
/// laravel-rust pins such a test to ONE connection, held inside a savepoint it opens for the
/// test and rolls back at the end (`db/migrations/refresh.rs:69-84`, `db/pools.rs:659`,
/// `SAVEPOINT laravel` at `:677`). Every trait method in this module crosses
/// [`bridge::call_result`], which runs on the bridge runtime's thread and must therefore acquire
/// a connection of its own — and cannot. Measured on this crate: the same `SELECT` answers
/// instantly on the scope thread and, across the bridge, times out five seconds later saying
/// "a test that refreshes the database runs on one connection, and an unfinished transaction or
/// query is holding it".
///
/// So the split is deliberate. [`super::bridge`]'s tests prove the context and the thread hop,
/// [`tests`] proves what each plan binds and in what order, and this module proves the one thing
/// neither can: that the pinned text is SQL SQLite accepts against the schema the migrations
/// actually build.
///
/// Each test here was checked by breaking the code it covers, because a database test that cannot
/// fail is worse than none. Removing the guard from [`GraphRows::unpost`] fails the second test
/// with `database disk image is malformed`. Swapping the `'delete'` command for its own fallback
/// fails the first the same way. Dropping the transaction out of [`GraphRows::repost`] fails the
/// third, which is the only one that can see it. Note that the first needs the source row to have
/// MOVED since posting: while the row still matches the index, a plain `DELETE` removes the posting
/// by accident and the two are indistinguishable.
#[cfg(test)]
mod sqlite {
    use super::*;
    use crate::models::data_graph::fts_terms;
    use laravel::Application;

    fn at() -> Timestamp {
        Timestamp::from_second(1_796_896_800).expect("2026-12-10T10:00:00Z")
    }

    fn later() -> Timestamp {
        Timestamp::from_second(1_796_896_860).expect("a minute on, 10:01:00Z")
    }

    fn draft(key: &str) -> GraphDraft {
        GraphDraft {
            kind: "contact".to_owned(),
            key: key.to_owned(),
            value: Some("Ann Grech".to_owned()),
            source: Some("test".to_owned()),
            first_seen_at: at(),
            last_confirmed_at: at(),
        }
    }

    /// One row's posting values, in `fts_columns` order: key, value, kind.
    fn values(key: &str) -> Vec<String> {
        vec![key.to_owned(), "Ann Grech".to_owned(), "contact".to_owned()]
    }

    /// The connection the test's own savepoint runs on.
    async fn connection() -> AnyConnection {
        db::default_connection().expect("the testing application has a default connection")
    }

    /// How many postings a query finds, with the terms built the way the model builds them.
    async fn found(connection: &AnyConnection, query: &str) -> usize {
        let Some(terms) = fts_terms(query) else {
            return 0;
        };
        read_on(
            connection,
            FTS_SEARCH_SQL,
            vec![terms.into(), "contact".to_owned().into(), 25usize.into()],
        )
        .await
        .unwrap_or_else(|error| panic!("`{FTS_SEARCH_SQL}` failed: {error}"))
        .len()
    }

    /// Rows a blank-query read sees, posted or not.
    async fn live(connection: &AnyConnection) -> usize {
        read_on(
            connection,
            LIVE_SQL,
            vec!["contact".to_owned().into(), 25usize.into()],
        )
        .await
        .unwrap_or_else(|error| panic!("`{LIVE_SQL}` failed: {error}"))
        .len()
    }

    /// `indexed_at` exactly as the column holds it, which is what v2's bound [`Timestamp`] puts
    /// there rather than v1's `datetime('now')` (D-GS-8).
    async fn stamped(connection: &AnyConnection, rowid: i64) -> Option<String> {
        connection
            .query(INDEXED_AT_SQL)
            .bind(rowid)
            .select_one()
            .await
            .unwrap_or_else(|error| panic!("`{INDEXED_AT_SQL}` failed: {error}"))
            .and_then(|row| {
                row.try_get::<Option<String>>("indexed_at")
                    .expect("a text column")
            })
    }

    #[laravel::test(app = crate::testing::create)]
    async fn the_delete_command_removes_a_real_posting(_app: Application) {
        let connection = connection().await;
        let rowid = insert_on(&connection, draft("repost.test"))
            .await
            .expect("the insert runs against the migrated schema");

        // v1's first store, proved on the row rather than on a plan: the write is live to a blank
        // query, invisible to a MATCH, and un-stamped, because the posting is a later unit
        // (`data_graph.py:66-68`).
        assert_eq!(live(&connection).await, 1, "the row is there");
        assert_eq!(
            found(&connection, "grech").await,
            0,
            "nothing is posted yet"
        );
        assert_eq!(stamped(&connection, rowid).await, None);

        repost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("repost.test"),
            false,
            at(),
        )
        .await
        .expect("the first repost stamps and posts");
        assert_eq!(found(&connection, "grech").await, 1, "the posting is real");
        // `indexed_at` is TEXT. v2 writes the framework's ISO rendering of the CALLER's instant;
        // v1 wrote `datetime('now')`, which is space-separated and second-granular
        // (`search_expander_service.py:162`). Both text forms sort the same way, so this only
        // matters to anything that compares the string rather than the moment. Measured here, and
        // it says the crate's `time_precision` default of 6 costs nothing at a whole second.
        assert_eq!(
            stamped(&connection, rowid).await.as_deref(),
            Some("2026-12-10T10:00:00+00:00"),
            "the caller's instant is what the column holds, in the bound form (D-GS-8)"
        );

        // The source row moves on, which is what happens between a `save()` and the posting work
        // that follows it (`data_graph.py:66-68` hands the rowid over, the expander reads later).
        write_on(
            &connection,
            "UPDATE data_graph SET value = ? WHERE rowid = ?",
            vec!["Bob Newname".to_owned().into(), rowid.into()],
        )
        .await
        .expect("the row's text changed");

        // Now remove the posting the index ACTUALLY holds. This is the property
        // `_fts_delete.py:1-11` exists for, and the only shape that can show it: the `'delete'`
        // command is told the indexed values and never reads the source row (`_fts_delete.py:6-7`),
        // so it clears the entry. A plain `DELETE` does the opposite: it re-reads the row, derives
        // the terms for "Bob Newname", and removes the wrong postings. Measured on this schema the
        // very next MATCH answers `database disk image is malformed` — the corruption
        // `_fts_delete.py:3-5` warns of, reproduced. With the source row left matching, the
        // fallback removes the posting by accident, so an unchanged row proves nothing either way:
        // the divergence is what makes this assertion worth writing.
        unpost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("repost.test"),
        )
        .await
        .expect("an unpost of a posted row is not an error");
        assert_eq!(
            found(&connection, "grech").await,
            0,
            "the command removed the posting the index held; a plain DELETE strands it"
        );
        assert_eq!(
            found(&connection, "newname").await,
            0,
            "and the row's newer text was never indexed by it"
        );
        assert_eq!(live(&connection).await, 1, "the base row survives");

        // Re-adding after a removal must land once, not twice, which is the other half of what a
        // stranded posting would break.
        repost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("repost.test"),
            false,
            later(),
        )
        .await
        .expect("posted again");
        assert_eq!(found(&connection, "grech").await, 1, "one posting, not two");
    }

    #[laravel::test(app = crate::testing::create)]
    async fn an_unpost_of_an_unposted_row_writes_nothing(_app: Application) {
        let connection = connection().await;
        let rowid = insert_on(&connection, draft("never.test"))
            .await
            .expect("insert");

        // D-GS-3 against the real index. The `'delete'` command for a row that was never posted
        // does not fail — it strands a tombstone that corrupts the next match, which is exactly
        // why the guard is a read of `indexed_at` and not a caller's flag.
        unpost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("never.test"),
        )
        .await
        .expect("an unposted row is not an error");
        assert_eq!(stamped(&connection, rowid).await, None);
        assert_eq!(live(&connection).await, 1, "and the row survives");

        unpost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("never.test"),
        )
        .await
        .expect("twice is still nothing to do");
        assert_eq!(found(&connection, "grech").await, 0);
    }

    #[laravel::test(app = crate::testing::create)]
    async fn a_failed_posting_takes_the_stamp_back_down(_app: Application) {
        let connection = connection().await;
        let rowid = insert_on(&connection, draft("atomic.test"))
            .await
            .expect("insert");
        repost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("atomic.test"),
            false,
            at(),
        )
        .await
        .expect("posted");
        let first = stamped(&connection, rowid).await.expect("stamped once");

        // Remove the index mid-flight, so the stamp succeeds and the posting that follows cannot.
        // v1 would keep the stamp: its FTS legs are each wrapped in a warning-only handler
        // (`search_expander_service.py:178-179`, `:195-199`) inside a transaction it commits
        // anyway, which leaves a row claiming to be indexed with nothing in the index. D-GS-5 is
        // the deliberate divergence, so this is the test that pins it.
        connection
            .query("DROP TABLE data_graph_fts")
            .statement()
            .await
            .expect("the index goes away inside the test's own savepoint");

        let outcome = repost_on(
            &connection,
            &DATA_GRAPH_SEARCH,
            rowid,
            &values("atomic.test"),
            true,
            later(),
        )
        .await;
        assert!(
            outcome.is_err(),
            "a repost whose posting cannot be written must fail, not warn"
        );
        assert_eq!(
            stamped(&connection, rowid).await.as_deref(),
            Some(first.as_str()),
            "the second stamp must have rolled back with the posting"
        );
    }
}
