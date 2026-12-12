//! The shared `data_graph` row — v1 `models/data_graph.py` (144 lines), plus the
//! declared search footprint of v1 `contracts/search_config.py` (56 lines).
//!
//! Baseline, stated once for the whole contact lane: v1 here is the SHIPPED tree
//! `/Users/dylangrech/.chalie/app/backend` = **1.4.5**. `/Users/dylangrech/dev/chalie-v1tip`
//! is 1.4.3 and `/Users/dylangrech/dev/chalie-rust/backend` is 1.4.1; all four files of this
//! vertical are md5-identical between 1.4.5 and 1.4.3, and `models/data_graph.py` +
//! `contracts/search_config.py` both DIFFER from the 1.4.1 copy that sits inside every
//! worktree clone. No relative read of `backend/` appears in this file or its tests.
//!
//! Oracle: `/Users/dylangrech/.chalie/venv/bin/python` — 3.11.14 (Clang 17.0.0),
//! caldav 3.7.0, icalendar 7.3.0, vobject 0.9.9, imapclient 4.1.0, requests 2.34.2,
//! PyYAML 6.0.3. Scripts and transcripts: `/private/tmp/contactidx-probes/`
//! (`contact_index_probes.py`, `expander_probes.py`, `wordclass_probe.py`, `.out` beside
//! each). Library behaviour is attributed to the library: the ranking, stemming and
//! prefix rules the FTS leg relies on belong to SQLite's `porter unicode61` tokenizer
//! (`schema.sql:395-399`), which v1 does not own either.
//!
//! # The v1 method map this file carries
//!
//! | v1 | line | here |
//! |---|---|---|
//! | `DataGraphRow.__columns__` | `:23-28` | the `#[model]` struct below (17 columns, same order) |
//! | `get_table` | `:31-32` | `#[model(table = "data_graph")]` |
//! | `__search__ = DATA_GRAPH_SEARCH` | `:53` | [`DATA_GRAPH_SEARCH`] |
//! | `_REINFORCE_BOOST = 0.05` | `:55` | [`REINFORCE_BOOST`] |
//! | `__init_subclass__` → `register_kind` | `:57-61` | [`KindRegistry::register`] (fork F1) |
//! | `save` → `_sync_search_index` on insert only | `:63-69` | [`GraphRows::save_posted`] (one call for the INSERT and its posting); [`GraphRows::confirm`] does not post |
//! | `_sync_search_index` → `enqueue` | `:70-79` | [`GraphRows::post`] (fork F2) |
//! | `_purge_search_index` → `fts5_external_delete` | `:81-91` | [`GraphRows::unpost`] |
//! | `live(kind=None)` | `:93-96` | [`GraphRows::live`] + [`LIVE_SQL`] |
//! | `search(query, k)` — the term builder | `:98-101` | [`fts_terms`] |
//! | `search(query, k)` — the FTS5 leg | `:102-119` | [`GraphRows::fts`] + [`FTS_SEARCH_SQL`] |
//! | `records_page(kind, q, limit, offset)` | `:121-134` | not ported — see "Out of scope" |
//! | `reinforce` | `:136-144` | [`GraphRow::reinforce_at`] |
//! | `Model.save` insert column list | `model.py:100-119` | [`GraphDraft`] (the six columns v1 names) |
//!
//! # Out of scope, deliberately
//!
//! * `records_page` (`data_graph.py:121-134`) is the memory-map's page reader, not a contact
//!   read. Nothing in the contact lane calls it, and `ContactIndex` (`contact_resolver.rs:28-32`)
//!   cannot express its `(kind, q, limit, offset)` page. Say the word and it lands here too.
//! * The expander worker (`services/search_expander_service.py`, 207 lines) has no v2 port at
//!   all (`grep -rn search_expander rust/src`: zero hits). v1 queues `("data_graph", rowid)` on
//!   a thread-owned store and a background thread posts the FTS row. Here the posting is part of
//!   the write instead — fork F2.
//!
//! # Divergences from v1 in this file, numbered so a call site can cite them
//!
//! * **D-PG-1** — a purge of a row with no posting asks for nothing. v1 calls
//!   `fts5_external_delete` unconditionally (`data_graph.py:81-91`) and swallows every
//!   failure it produces (`_fts_delete.py:30-39` ends in a `logger.warning`), because
//!   Python has exceptions to drop. This seam answers `Result`, and a `'delete'` command
//!   for a rowid with nothing left is `database disk image is malformed` (`A35`) — an
//!   outcome with no safe equivalent to swallowing. So [`GraphStore::posted`] gates it.
//!   Same visible result (the index ends unchanged, the caller continues), no warning and
//!   no damaged index. Pinned by
//!   `a_purge_of_a_never_posted_row_asks_for_no_delete_at_all` and
//!   `a_second_purge_of_the_same_row_asks_for_nothing_the_first_one_already_deleted`,
//!   both of which assert a CALL COUNT of zero rather than an `Ok`.
//! * **D-PG-2** — that gate reads a column, not the index, because there is no way to
//!   ask FTS5 membership cheaply: a rowid read on an external-content table answers from
//!   the BASE row for every content row whether or not it was posted (`A20`-`A23`). So a
//!   posting removed behind the port's back still looks live and its delete IS asked for.
//!   v1's only purge caller deletes the base row immediately after
//!   (`migration_015_purge_document_data_graph_rows.py:39-41`) so it never meets this;
//!   here it is surfaced as an error rather than a corruption, pinned by
//!   `a_purge_whose_delete_fails_keeps_the_stamp_so_a_retry_can_still_try`.
//!
//! # Style forks, for `rust/plan/agent-style-forks.md` (its owner writes it, not this lane)
//!
//! * **F1** — v1 registers a kind in `__init_subclass__` (`data_graph.py:57-61`), a hook Rust has
//!   no equivalent of. Rust shape: an owned [`KindRegistry`] the consumer builds, rather than a
//!   module-global `dict` behind a `OnceLock`. Owned rather than global because v1's registry is
//!   filled by import order, and a process-wide copy of that in Rust would make these tests
//!   order-sensitive across threads for no gain. Cost to switch: `OnceLock<RwLock<BTreeMap>>`
//!   plus three one-line free functions, ~15 lines.
//! * **F2** — v1's FTS post is asynchronous (queue + worker, and the `except` at
//!   `data_graph.py:74-79` means a save never fails because the index could not be told). Here
//!   the post is one operation of [`GraphRows`], issued inside [`GraphRows::save_posted`]. Measured
//!   consequence (`expander_probes.py` Q2a): in v1 a freshly stored contact is INVISIBLE to
//!   `search()` until the worker has run — `search('ann')` answered `[]` with the row present in
//!   `data_graph` and `indexed_at` NULL, and answered the row only after `_process` (`Q3b`/`Q3c`).
//!   This port is strictly more timely, never less correct. It has to be: v2 has no worker, so a
//!   queued-but-unposted index would leave the contact lane permanently unsearchable.
//! * **F3** — the `allow(async_fn_in_trait)` attribute is this repo's existing answer for
//!   model reads (`models/tool_calls.rs:41`). This file stays synchronous on purpose:
//!   `ContactIndex` is held as `Arc<dyn ContactIndex>` (`mail/capability.rs:365`,
//!   `mail/carddav.rs:404`), and an `async` method would make that object type illegal
//!   without a boxed-future signature. The consequence
//!   — no synchronous path to SQLite exists in laravel-rust 0.2.0 — is recorded on [`GraphRows`],
//!   which is the seam the registration wave bridges.

use std::collections::BTreeMap;
use std::sync::Arc;

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "data_graph")]
pub struct DataGraph {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub value: Option<String>,
    #[default]
    pub storage_strength: f64,
    #[default]
    pub retrieval_weight: f64,
    #[default]
    pub salience_score: f64,
    #[default]
    pub evidence_count: i64,
    #[default]
    pub first_seen_at: Timestamp,
    #[default]
    pub last_confirmed_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
    pub source: Option<String>,
    pub deleted_at: Option<Timestamp>,
    #[default]
    pub active: bool,
    pub indexed_at: Option<Timestamp>,
    pub valid_from: Option<Timestamp>,
    pub valid_to: Option<Timestamp>,
}

/// v1 `DataGraphRow._REINFORCE_BOOST` (`data_graph.py:55`).
pub const REINFORCE_BOOST: f64 = 0.05;

/// v1 `SearchConfig` (`contracts/search_config.py:7-17`): the declared search
/// footprint of a searchable model — which base table its sidecar indexes, and
/// which columns each posting is built from.
///
/// Every field is `&'static str`: v1's only instance is a module constant
/// (`:20-26`) built from literals, so an owned `String` here would be a
/// per-value allocation with no reader that could use the ownership.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchConfig {
    pub base_table: &'static str,
    pub fts_table: &'static str,
    /// The FTS5 column ORDER. `_fts_delete` requires the caller's values in this
    /// exact order (`services/_fts_delete.py:23-24`), so the tuple order is wire,
    /// not tidiness.
    pub fts_columns: &'static [&'static str],
    /// The columns whose text is indexed. v1 reads `text_columns + kind_column`,
    /// de-duplicated, for its existence check (`search_expander_service.py:125-128`).
    pub text_columns: &'static [&'static str],
    pub kind_column: Option<&'static str>,
    /// v1's default `"indexed_at"` (`:14`): the freshness column, NULL = never posted.
    pub indexed_column: &'static str,
    /// v1's default `"deleted_at IS NULL"` (`:15`), the self-heal scan predicate.
    pub heal_where: &'static str,
}

/// v1 `DATA_GRAPH_SEARCH` (`contracts/search_config.py:20-26`), verbatim.
/// `heal_where` is NOT the dataclass default here — v1 narrows it with
/// `AND active = 1`, so a demoted row is never re-posted by a heal scan.
pub const DATA_GRAPH_SEARCH: SearchConfig = SearchConfig {
    base_table: "data_graph",
    fts_table: "data_graph_fts",
    fts_columns: &["key", "value", "kind"],
    text_columns: &["key", "value"],
    kind_column: Some("kind"),
    indexed_column: "indexed_at",
    heal_where: "deleted_at IS NULL AND active = 1",
};

/// v1's two registries — `_REGISTRY` of kinds (`search_config.py:30-38`) and
/// `_TABLE_REGISTRY` of base tables (`:41-53`) — as one owned map.
///
/// v1 fills the kind registry from `__init_subclass__` (`data_graph.py:57-61`),
/// which is why *declaring a model class* is what makes a kind searchable. Here a
/// kind registers itself when its row type is built (fork F1). A `None` config is
/// representable because v1's `register_kind` accepts one (`:33-34`) and
/// `is_searchable` reads `is not None` (`:37-38`): a kind may be registered as
/// explicitly unsearchable, which is not the same as being absent.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KindRegistry {
    kinds: BTreeMap<&'static str, Option<&'static SearchConfig>>,
}

impl KindRegistry {
    /// v1 `register_kind` (`search_config.py:33-34`): last writer wins, never an error.
    pub fn register(&mut self, kind: &'static str, config: Option<&'static SearchConfig>) {
        self.kinds.insert(kind, config);
    }

    /// v1 `is_searchable` (`:37-38`). This is the guard that makes the expander skip a
    /// row whose kind carries no config (`search_expander_service.py:138-143`), and the
    /// reason v1's `user_specific` rows never reached `data_graph_fts` at all — observed
    /// live: `[SES] no search config for kind=user_specific rowid=4 — skipping`.
    pub fn is_searchable(&self, kind: &str) -> bool {
        matches!(self.kinds.get(kind), Some(Some(_)))
    }

    /// The config a kind posts under — v1's `config_for_table` (`:48-49`) reached by
    /// kind instead of by table, since one table carries many kinds.
    pub fn config_for(&self, kind: &str) -> Option<&'static SearchConfig> {
        self.kinds.get(kind).copied().flatten()
    }
}

// The `?`-placeholder text v1 issues, kept as constants so the bridge and the tests
// quote ONE statement. Captured, not transcribed: `contact_index_probes.py` P1a-P1c
// bound a recording connection under `Model.bind` and printed what `Query` built.

/// v1 `ContactRow.active_by_key` (`contact.py:27-31` through `Query`).
pub const ACTIVE_BY_KEY_SQL: &str =
    "SELECT * FROM data_graph WHERE kind = ? AND key = ? AND active = 1 LIMIT 1";

/// v1 `live(kind).order_by("key ASC").limit(n)` (`data_graph.py:93-96`, used at
/// `carddav_handler.py:202-205`): P1a's captured text, whose bound values were
/// `('contact', 1, None, 3)` — the `active = ?` hole is `1`, the `deleted_at IS ?`
/// hole is `None`.
pub const LIVE_SQL: &str = "SELECT * FROM data_graph WHERE kind = ? AND active = 1 \
                            AND deleted_at IS NULL ORDER BY key ASC LIMIT ?";

/// v1 `DataGraphRow.search` (`data_graph.py:102-116`): P1c's captured text, whose
/// bound terms were `"ann"* OR "grech"*`. Ranking, stemming and the prefix match are
/// SQLite's, not v1's.
pub const FTS_SEARCH_SQL: &str = "SELECT d.* FROM data_graph_fts \
                                  JOIN data_graph d ON d.rowid = data_graph_fts.rowid \
                                  WHERE data_graph_fts MATCH ? AND d.kind = ? \
                                  AND d.active = 1 AND d.deleted_at IS NULL \
                                  ORDER BY data_graph_fts.rank LIMIT ?";

/// The stamp v1's `_mark_indexed` writes (`search_expander_service.py:161-164`),
/// **bound to the caller's clock instead of generated by SQL.**
///
/// v1's literal statement is
/// `UPDATE {base_table} SET {indexed_column} = datetime('now') WHERE rowid = ?` —
/// measured (`expander_probes.py` Q3b), and it stores SQL's space-separated,
/// second-precision form (`2026-12-11 22:18:45`) into a column whose every other writer
/// is Python's `utc_now().isoformat()` (`2026-12-11T22:16:25.762659+00:00`, P8a). So one
/// v1 column holds two shapes.
///
/// v2 writes one shape here, by ruling. The hazard is the string comparison:
/// `records_page` orders by `last_accessed_at … DESC, first_seen_at DESC`
/// (`data_graph.py:130`, read off the shipped tree) and SQLite compares those as TEXT,
/// so a column holding both shapes is silently reordered — `' '` (0x20) sorts below
/// `'T'` (0x54), which is the exact trap `agent/review_window.rs:223` documents for
/// window bounds. `indexed_at` is not in that ORDER BY today, but it is read back as a
/// [`Timestamp`] and tested (`GraphStore::reindex`'s `prior_indexed` guard), and a
/// column with two shapes forces every reader's parser to accept both. One form
/// removes the question.
///
/// The value bound is a `laravel::time::Timestamp`, rendered by the bridge — never by a
/// hand-rolled renderer in this file, and never by `chrono` (ruling D17: the clock is
/// jiff, reached through `services::locale::utc_now()`).
pub const MARK_INDEXED_SQL: &str = "UPDATE data_graph SET indexed_at = ? WHERE rowid = ?";

/// v1 `_mark_indexed`'s posting (`:174-177`), column order from `fts_columns`.
pub const FTS_POST_SQL: &str =
    "INSERT INTO data_graph_fts(rowid, key, value, kind) VALUES (?, ?, ?, ?)";

/// v1 `_delete_fts` (`:189-194`) — the FTS5 `'delete'` command, the only correct
/// removal on an external-content table, because a plain `DELETE` re-reads the
/// source row and strands postings once it is gone (`_fts_delete.py:1-11`).
pub const FTS_DELETE_SQL: &str = "INSERT INTO data_graph_fts(data_graph_fts, rowid, key, value, kind) \
     VALUES('delete', ?, ?, ?, ?)";

/// v1 `_delete_fts`'s fallback for a standalone (non-`content=`) FTS table
/// (`:195-199`; the same idiom at `_fts_delete.py:36-39`). Probed live:
/// `expander_probes.py` Q9 — the row is dropped.
pub const FTS_FALLBACK_SQL: &str = "DELETE FROM data_graph_fts WHERE rowid = ?";

/// v1 `search`'s term builder (`data_graph.py:99-101`), exactly:
/// `safe = re.sub(r"[^\w\s]", " ", query or "")` then
/// `terms = " OR ".join(f'"{w}"*' for w in safe.split() if w)`.
///
/// `None` is v1's `if not terms: return []` (`:102-103`) — no SQL is issued for a
/// blank or punctuation-only query, which is load-bearing rather than tidy: a raw
/// `MATCH ''` raises `sqlite3.OperationalError: fts5: syntax error near ""` on the
/// shipped interpreter (P3d), and `ContactSource::list("")` must reach v1's
/// `key ASC` scan instead (`carddav_handler.py:201-205`, demanded by
/// `mail/carddav.rs:333-338` D7).
///
/// Case is PRESERVED in the terms, as in v1 — SQLite folds at tokenize time, not
/// here. `wordclass_probe.py` compared the kept/dropped class of 60+ characters
/// (letters, digits, `_`, `·`, NBSP, tab, CR, combining marks, `½`, `⁴`, `ℕ`, CJK,
/// Hebrew, Arabic, ZWSP, BOM, U+3000, emoji, quote and dash variants) against
/// Python's `[\w\s]`: zero differences, so `is_alphanumeric() || is_whitespace() || '_'`
/// is the same class as v1's regex for this rule.
pub fn fts_terms(query: &str) -> Option<String> {
    let sanitised: String = query
        .chars()
        .map(|ch| {
            if ch == '_' || ch.is_alphanumeric() || ch.is_whitespace() {
                ch
            } else {
                ' '
            }
        })
        .collect();
    let terms = sanitised
        .split_whitespace()
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<String>>()
        .join(" OR ");
    if terms.is_empty() {
        return None;
    }
    Some(terms)
}

/// v1's value comparison (`contact.py:49`): `(value or "").lower().strip()`.
///
/// Python's `str.strip()` removes Unicode whitespace at both ends and `str.lower()`
/// is simple case mapping; Rust's `str::trim` removes `char::is_whitespace` and
/// `to_lowercase` is full case folding. The two agree on every value this lane
/// writes — a display name or a JSON profile — and diverge only for a handful of
/// special-casing characters (`İ`, `ẛ`, `Σς` sequences), listed in the probes.
pub fn fold_value(value: Option<&str>) -> String {
    value.unwrap_or_default().trim().to_lowercase()
}

/// The columns v1's insert names. `Model.save` writes only what is in
/// `self.__dict__` (`model.py:100-104`), and `ContactRow.store` sets exactly these
/// six — captured at P6b: a returned insert row carries `first_seen_at`, `id`,
/// `key`, `kind`, `last_confirmed_at`, `source` and `value`, and nothing else, so
/// `storage_strength`, `retrieval_weight`, `salience_score`, `evidence_count` and
/// `active` all come from the table's DEFAULTs (`schema.sql:373-382`, and the same
/// defaults in v2's migration `2026_12_02_000400_create_memory_tables.rs`).
/// That is also why `#[default]` on those fields is correct and not decoration:
/// laravel-rust omits a `#[default]` column from a create ("A create must set
/// every column except `Option` columns, `#[default]` columns, the key, and the
/// timestamps", `laravel-rust-database-0.2.0/src/model/mod.rs:190-193`), so the
/// DDL answers exactly as v1's does. Writing `Default::default()` values instead
/// would store `0.0` where v1 stores `0.5`/`1.0`/`1`/active.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphDraft {
    pub kind: String,
    pub key: String,
    pub value: Option<String>,
    pub source: Option<String>,
    pub first_seen_at: Timestamp,
    pub last_confirmed_at: Timestamp,
}

impl GraphDraft {
    /// The `fts_columns` values a posting carries for this row, in v1's order and
    /// with v1's coercion: `_mark_indexed` posts `fts_vals.get(col) or ''`
    /// (`search_expander_service.py:172`), so a NULL — or empty — value is posted as
    /// empty text and the row still matches on the key leg (Q7a/Q7b).
    pub fn posting_values(&self, config: &SearchConfig) -> Vec<String> {
        posting_values(config, &self.kind, &self.key, self.value.as_deref())
    }
}

/// One `data_graph` row as the contact lane reads it.
///
/// A projection rather than the `#[model]` struct, for the same reason
/// `models/tool_calls.rs:64-80` answers its three reads with `Call`/`Detail`/`Child`
/// instead of `ToolCall`: `#[model]` bolts a `__connection` onto every instance
/// (`laravel-rust-model-macros-0.2.0/src/model.rs:193`), so a hydrated row cannot be
/// built outside a create, and this lane expresses writes as [`GraphDraft`] anyway.
/// v1 hydrates the whole row (`data_graph.py:118` → `Model.hydrate`, `model.py:39-40`);
/// these are the columns its contact path actually reads — `key`, `value`,
/// `evidence_count`, `storage_strength`, `retrieval_weight`, `first_seen_at`,
/// `last_confirmed_at`, `last_accessed_at`, `source`, `active`, `indexed_at`
/// (`contact.py:43-50`, `data_graph.py:136-144`, `search_expander_service.py:151-159`).
#[derive(Clone, Debug, PartialEq)]
pub struct GraphRow {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub value: Option<String>,
    pub storage_strength: f64,
    pub retrieval_weight: f64,
    pub evidence_count: i64,
    pub first_seen_at: Timestamp,
    pub last_confirmed_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
    pub source: Option<String>,
    /// `active_by_key` filters on `active = 1` but NOT on this column
    /// (`contact.py:29-31`), so a row this lane hands back may be soft-deleted and
    /// the caller must be able to see that.
    pub deleted_at: Option<Timestamp>,
    pub active: bool,
    pub indexed_at: Option<Timestamp>,
}

/// The shared body of [`GraphDraft::posting_values`] and
/// [`GraphRow::posting_values`]: one copy of v1's `or ''` rule, so a draft and a
/// hydrated row can never post differently for the same content.
fn posting_values(
    config: &SearchConfig,
    kind: &str,
    key: &str,
    value: Option<&str>,
) -> Vec<String> {
    config
        .fts_columns
        .iter()
        .map(|column| match *column {
            "key" => key.to_string(),
            "kind" => kind.to_string(),
            _ => value
                .filter(|text| !text.is_empty())
                .unwrap_or_default()
                .to_string(),
        })
        .collect()
}

/// The store this row type lives in: ten methods. Eight of them are exactly one SQL
/// statement apiece; the other two ([`GraphRows::repost`], [`GraphRows::save_posted`])
/// exist because v1 runs a MULTI-statement unit inside one transaction, and a sync
/// `Arc<dyn GraphRows>` hopped across a runtime boundary cannot hold a connection
/// between calls — so a multi-statement unit has to be ONE method to be atomic.
///
/// Synchronous, because the only holder of this lane — `ContactIndex`
/// (`contact_resolver.rs:28-32`) — is a frozen sync trait held as
/// `Arc<dyn ContactIndex>` (`mail/capability.rs:365`, `mail/carddav.rs:404`).
///
/// # The seam contract, one row per method
///
/// Round trips counts SEPARATE STATEMENTS, which is what your runtime hop costs you.
/// `must be atomic` answers the question that decides whether the adapter has to hold a
/// connection across calls: everywhere it says **no**, one statement, one borrow, done;
/// everywhere it says **yes**, the pairing is already inside a method, so it is still
/// one call and still one round trip.
///
/// | method | statement it must execute | rows back | round trips | must be atomic |
/// |---|---|---|---|---|
/// | `active_by_key` | `SELECT * FROM data_graph WHERE kind = ? AND key = ? AND active = 1 LIMIT 1` | 0 or 1 row — the OLDEST active one, no `ORDER BY`, no `deleted_at` filter (v1's, verbatim) | 1 | no |
/// | `live` | `SELECT * FROM data_graph WHERE kind = ? AND active = 1 AND deleted_at IS NULL ORDER BY key ASC LIMIT ?` | rows in `key` order, including never-posted ones | 1 | no |
/// | `fts` | `SELECT d.* FROM data_graph_fts JOIN data_graph d ON d.rowid = data_graph_fts.rowid WHERE data_graph_fts MATCH ? AND d.kind = ? AND d.active = 1 AND d.deleted_at IS NULL LIMIT ?` | rows in rank order | 1 | no |
/// | `insert` | `INSERT INTO data_graph (kind, key, value, source, first_seen_at, last_confirmed_at) VALUES (?, ?, ?, ?, ?, ?)` | the new rowid | 1 | **yes — with its stamp and post** |
/// | `confirm` | `UPDATE data_graph SET storage_strength = ?, retrieval_weight = ?, evidence_count = ?, last_confirmed_at = ?, last_accessed_at = ? WHERE id = ?` | nothing | 1 | no |
/// | `stamp` | `UPDATE data_graph SET indexed_at = ? WHERE rowid = ?` | nothing | 1 | **yes — it is part of `repost`** |
/// | `post` | `INSERT INTO data_graph_fts(rowid, key, value, kind) VALUES (?, ?, ?, ?)` | nothing | 1 | **yes — it is part of `repost`** |
/// | `unpost` | `INSERT INTO data_graph_fts(data_graph_fts, rowid, key, value, kind) VALUES('delete', ?, ?, ?, ?)`, falling back to `DELETE FROM data_graph_fts WHERE rowid = ?` | nothing; an ERROR for a rowid with no posting (`A35`) | 1 | **yes — it is part of `repost`** |
/// | `repost` (default) | stamp → `'delete'` only if `drop_prior` → post | nothing | 3 statements, **1 call** | **yes** |
/// | `save_posted` (default) | insert → stamp → post (never a `'delete'`) | the new rowid | 3 statements, **1 call** | **yes** |
///
/// # Round trips, per operation the contact lane performs
///
/// | operation | seam calls, in order | statements |
/// |---|---|---|
/// | `store` new key | `active_by_key` → `save_posted` | 1 + (1 + 1 + 1) |
/// | `store` same value | `active_by_key` → `confirm` | 1 + 1 |
/// | `store` contradicting value | `active_by_key` → `save_posted` | 1 + (1 + 1 + 1) |
/// | `search` blank query | `live` | 1 |
/// | `search` with terms | `fts` | 1 |
/// | `reindex` (the self-heal shape) | `repost` | 3 |
/// | `purge` | `unpost`, and **only** when [`GraphStore::posted`] says a posting exists | 1, or 0 |
///
/// So the transaction answer the brief asked for, in one sentence: **two units want one
/// connection, and both are already methods.** `repost` is v1's worker transaction —
/// `with Database.transaction()` (`search_expander_service.py:145-146`) passing the one
/// `conn` into `_mark_indexed` (`:148-150`); `save_posted` is the pair you asked me to
/// name this turn, because your own bridge design says a pooled connection cannot
/// survive two round trips over the hop, and v1's `save()`-then-post is two round trips
/// unless a method binds them. A bridge that implements only the eight primitives is
/// correct but non-atomic (recorded as `D-CI-2`); a bridge that overrides these two
/// gets v1's durability with no change in this file. Nothing here needs a connection
/// held BETWEEN calls, so the `block_on`-nested-in-runtime problem stays theoretical.
///
/// **The bridge this needs, stated plainly.** laravel-rust 0.2.0 has no synchronous
/// query path: `db::default_connection()` is sync but every handle it hands out is a
/// future (`AnyConnection::query` → `AnyQuery`,
/// `laravel-rust-database-0.2.0/src/db/neutral.rs:235`), and `begin`/`transaction`
/// return `impl Future` (`laravel-rust-database-0.2.0/src/db.rs:931`, `:977` — that
/// crate's file, not this repo's `rust/src/db.rs`, which is 58 lines and has no
/// `begin` in it). That is the ONLY reason a production implementor of this trait
/// belongs to the registration wave; an earlier draft of this note also claimed the
/// runtime was missing, and that was wrong. Measured in the lock: tokio 1.54.1 is
/// already resolved (`Cargo.lock:3537`, with bytes, libc, mio, pin-project-lite,
/// signal-hook-registry, socket2 and tokio-macros as its deps), and 28 packages depend
/// on it — `laravel-rust-database` itself among them. What `rust/Cargo.toml` lacks is
/// the direct edge, so the bridge needs that one line and it adds ZERO names to the
/// 404 in the lock, exactly as `rustls` and `rustls-native-certs` did.
///
/// Two more facts the note relied on, kept because they are still true and now
/// qualified: there is no `rusqlite` in the graph (`sqlx-sqlite` only, 404 names) to
/// sidestep the runtime with, and the `block_on` at `mail/smtp.rs:3199-3213` is
/// test-only, spinning on a noop waker that cannot drive a pooled query. The seam stays
/// sync because each method is ONE hop to the runtime the bridge owns, never two.
///
/// Errors are `String` because that is the shape the seams of this crate answer
/// with (a `{"error": …}` value at the tool edge), and because v1's own index write
/// is allowed to fail silently (`data_graph.py:74-79`).
pub trait GraphRows: Send + Sync {
    /// [`ACTIVE_BY_KEY_SQL`]. `active = 1` only, deliberately NOT
    /// `deleted_at`-filtered, and no ORDER BY: v1's `Query.first()` is `LIMIT 1` over
    /// rowid order (`query.py:180-193`), so this answers the OLDEST active row. That is
    /// the whole flip-flop story — see `models/contact.rs`.
    fn active_by_key(&self, kind: &str, key: &str) -> Result<Option<GraphRow>, String>;

    /// [`LIVE_SQL`]. The blank-query leg of `ContactSource::list`, and the only read
    /// that sees a row before it has been posted.
    fn live(&self, kind: &str, limit: usize) -> Result<Vec<GraphRow>, String>;

    /// [`FTS_SEARCH_SQL`] with `terms` already built by [`fts_terms`]. A caller that
    /// got `None` from the builder must not call this at all.
    fn fts(&self, kind: &str, terms: &str, limit: usize) -> Result<Vec<GraphRow>, String>;

    /// v1 `Model.save()`'s insert of a row that had no id (`model.py:105-112`),
    /// naming only what [`GraphDraft`] carries — which is exactly the six columns
    /// `ContactRow.store` sets (`contact.py:45-48`), because `Model.save` writes only
    /// what is in `self.__dict__` (`model.py:100-104`). Answers the new rowid, as
    /// `cursor.lastrowid` does for v1 (`model.py:112`).
    ///
    /// It posts nothing. v1's posting belongs to a DIFFERENT PROCESS: `save()` hands
    /// the rowid to a queue (`data_graph.py:66-68` → `:70-78`) and
    /// `SearchExpanderService._mark_indexed` (`search_expander_service.py:148-179`)
    /// writes the other three statements some time later. v2 has no worker, so
    /// [`GraphStore::insert`] issues them in the same open, in v1's order.
    fn insert(&self, draft: &GraphDraft) -> Result<i64, String>;

    /// v1 `reinforce`'s write (`data_graph.py:136-144` → the UPDATE at
    /// `model.py:113-118`). It does NOT post: `_sync_search_index` runs only
    /// `if is_insert` (`data_graph.py:66-68`). Proved by spying the module-level
    /// `enqueue` — `expander_probes.py` Q1a `[('data_graph', 1)]` for the first
    /// store, Q8 `[]` for a same-value store, Q1b `[('data_graph', 2)]` for the
    /// contradicting insert. A reinforce could not invalidate a posting anyway: it
    /// touches no indexed column.
    fn confirm(&self, row: &GraphRow) -> Result<(), String>;

    /// v1 `_mark_indexed`'s first statement (`search_expander_service.py:161-164`),
    /// issued as [`MARK_INDEXED_SQL`] with the caller's `at` bound into it. Called
    /// before the old posting is dropped (`:168-169`) and before the new one is written
    /// (`:170-177`).
    ///
    /// `at` is a parameter, not SQL's `datetime('now')`: v2 keeps one timestamp form
    /// across the row so the string-ordered reads stay self-ordering. See
    /// [`MARK_INDEXED_SQL`].
    fn stamp(&self, rowid: i64, at: Timestamp) -> Result<(), String>;

    /// v1's posting statement ALONE: [`FTS_POST_SQL`], whose column order is
    /// `config.fts_columns` (`search_config.py:23`), written by
    /// `search_expander_service.py:174-177`. One statement, one round trip. Callers
    /// almost always want [`GraphRows::repost`], which is v1's whole trio; this is its
    /// last leg.
    fn post(&self, rowid: i64, config: &SearchConfig, values: &[String]) -> Result<(), String>;

    /// v1 `_purge_search_index` (`data_graph.py:81-91`) → `fts5_external_delete`
    /// (`services/_fts_delete.py:19-39`): [`FTS_DELETE_SQL`], falling back to
    /// [`FTS_FALLBACK_SQL`] when the table is not an external-content one.
    /// Measured consequence (`expander_probes.py` Q6a/Q6b): a purge removes the
    /// POSTING and leaves the base row, so the row disappears from `search` while the
    /// `live` scan still returns it — that asymmetry is v1's, not a defect of this
    /// port. Two more measurements, from `fts_delete_values2.py` and
    /// `fts_external_scan.py` on the shipped interpreter's own SQLite
    /// (`/Users/dylangrech/.chalie/venv/bin/python` 3.11.14, sqlite 3.53.3, an
    /// external-content table built to v1's DDL), bound how this may be called:
    ///
    /// * It deletes the rowid's postings even when the values handed to it are the
    ///   row's CURRENT ones rather than the ones that were posted (`A34`), so a caller
    ///   that has re-read the base row loses nothing. `A33` shows why that matters: an
    ///   `UPDATE` of the content row does not touch the index at all, so a posted row
    ///   keeps answering its old terms until something removes it.
    /// * A SECOND delete for the same rowid corrupts the table —
    ///   `sqlite3.DatabaseError: database disk image is malformed` (`A35`, same shape
    ///   at `A18`). This is the whole reason v1 guards the call with
    ///   `if prior_indexed is not None` (`search_expander_service.py:168`) and the
    ///   reason [`GraphStore::reindex`] keeps that guard rather than always deleting.
    ///
    /// Probe hygiene, learned the hard way here: `SELECT rowid FROM data_graph_fts`
    /// answers for EVERY row of the content table whether or not it was ever posted
    /// (`A20`-`A23`), because an external-content FTS5 table reads through. Only a
    /// `MATCH` measures the index. An earlier reading of P7b as "store posted these
    /// rows" was wrong for exactly that reason; `indexed_at` and `search()` are the
    /// evidence, and both say the posting is the worker's, not `save()`'s.
    fn unpost(&self, rowid: i64, config: &SearchConfig, values: &[String]) -> Result<(), String>;

    /// v1 `SearchExpanderService._process_row` (`search_expander_service.py:145-146`):
    /// `with Database.transaction() as conn: self._mark_indexed(conn, rowid, config)`,
    /// and `_mark_indexed` (`:148-177`) takes that one connection as an argument and
    /// issues, in this order, the stamp (`:161-164`), the previous posting's removal
    /// but ONLY `if prior_indexed is not None` (`:168-169` → `:181-194`), and the new
    /// posting (`:174-177`). Three statements, one connection, one transaction.
    ///
    /// This is the seam's ATOMIC unit, and it exists so the bridge never has to group
    /// statements itself: a per-statement method cannot ask for a transaction, so the
    /// ask lives here instead.
    ///
    /// `drop_prior` is v1's guard, and a caller must derive it from the row it holds,
    /// not from hope — a second `'delete'` command for a rowid with no posting left
    /// corrupts the table (`A35`, `database disk image is malformed`).
    ///
    /// The default implementation is v1's three statements in v1's order, so an
    /// in-memory fake inherits the sequence and stays honest about it. The PRODUCTION
    /// implementor must override it and run all three inside a single transaction on a
    /// single connection; without an override the port is correct but not atomic,
    /// which is recorded as a divergence in `services/contact_index.rs`.
    fn repost(
        &self,
        rowid: i64,
        config: &SearchConfig,
        values: &[String],
        drop_prior: bool,
        at: Timestamp,
    ) -> Result<(), String> {
        self.stamp(rowid, at)?;
        if drop_prior {
            self.unpost(rowid, config, values)?;
        }
        self.post(rowid, config, values)
    }

    /// The second atomic unit: v1's `Model.save()` INSERT (`model.py:100-119`) and the
    /// posting that must follow it, as one call.
    ///
    /// Why this is a method and not two: the rowid is produced BY the insert, so a
    /// caller cannot pre-bind it, and under the registration bridge every seam call is
    /// its own trip to the runtime — an INSERT in one and a `stamp`+`post` in the next
    /// can never share a transaction. v1 spends two round trips here too (one in
    /// `save()`, the trio in the expander's worker transaction,
    /// `search_expander_service.py:145-146`), so the DEFAULT keeps v1's order and v1's
    /// non-atomicity; an override collapses the three statements onto one connection
    /// inside one `db::transaction`, which is what answers `D-CI-2`'s write ordering by
    /// design instead of by luck.
    ///
    /// `config` is `Option` because postability is the caller's question, not this
    /// method's: a kind absent from the registry gets its row and no posting
    /// (`data_graph.py:71-72`), and this must not re-derive the answer.
    fn save_posted(
        &self,
        draft: &GraphDraft,
        config: Option<&SearchConfig>,
        at: Timestamp,
    ) -> Result<i64, String> {
        let id = self.insert(draft)?;
        let Some(config) = config else {
            return Ok(id);
        };
        // `drop_prior` is false by construction: a fresh rowid has never been posted
        // (`search_expander_service.py:152-158` reads `indexed_at` as NULL for it).
        self.repost(id, config, &draft.posting_values(config), false, at)?;
        Ok(id)
    }
}

impl GraphRow {
    /// v1 `DataGraphRow.reinforce` (`data_graph.py:136-144`), the arithmetic part.
    ///
    /// The order is v1's and it matters: `evidence_count` is incremented FIRST
    /// (`:138`), then the boost divides by `log2(count + 1)` of the INCREMENTED value
    /// (`:139`) — so a second sighting boosts by `0.05 / log2(3)`, measured as
    /// `0.5 → 0.5315464876785729` against the shipped venv (P6d). `storage_strength`
    /// is capped by `min(1.0, …)` (`:141`), `retrieval_weight` is RESET to 1.0
    /// (`:142`, it is not incremented), and both stamps move (`:143-144`) while
    /// `first_seen_at` never does. The write is [`GraphRows::confirm`], which v1
    /// performs by returning `self.save()` from the same expression.
    pub fn reinforce_at(&mut self, now: Timestamp) {
        self.evidence_count += 1;
        let boost = REINFORCE_BOOST / (self.evidence_count as f64 + 1.0).log2();
        self.storage_strength = 1.0_f64.min(self.storage_strength + boost);
        self.retrieval_weight = 1.0;
        self.last_confirmed_at = now;
        self.last_accessed_at = Some(now);
    }

    /// v1 `contact.py:49`'s left-hand side, evaluated on the value this row holds.
    pub fn folded_value(&self) -> String {
        fold_value(self.value.as_deref())
    }

    /// This row's posting values, in `fts_columns` order, with the same `or ''`
    /// coercion v1 applies (`search_expander_service.py:172`).
    pub fn posting_values(&self, config: &SearchConfig) -> Vec<String> {
        posting_values(config, &self.kind, &self.key, self.value.as_deref())
    }
}

/// v1 `DataGraphRow`'s two ClassVars — `KIND` (`data_graph.py:51`) and `__search__`
/// (`:53`) — as the trait that stands in for `__init_subclass__` (`:57-61`).
///
/// This is the repo's "traits, not if-chains" answer to v1's inheritance. In v1 the
/// act of *declaring a subclass* is what registers a kind for search
/// (`register_kind`, `contracts/search_config.py:33-34`), and a kind that wants out of
/// FTS opts out by overriding one ClassVar (`models/machine_state.py:25`). Here the
/// same two facts are two trait items, and [`GraphStore::new`] performs the
/// registration at wiring time.
pub trait GraphKind: Send + Sync {
    /// v1 `cls.KIND`: what the `kind` column holds and what every read filters on.
    fn kind(&self) -> &'static str;

    /// v1 `cls.__search__`. `None` is a declaration, not an absence: it is the first
    /// thing `_sync_search_index` tests (`:71-72`) and it is exactly what
    /// `models/machine_state.py:25` sets to keep the `machine_state` kind out of the
    /// index. The default is the base class's value (`:53`) because that override is
    /// the only one the shipped tree makes.
    fn search_config(&self) -> Option<&'static SearchConfig> {
        Some(&DATA_GRAPH_SEARCH)
    }
}

/// What one upsert did to the table.
///
/// v1 answers with the row (`contact.py:44-54`) and every caller in the shipped tree
/// throws it away (`contact_service.py:27` returns it, `contact_resolver.py:41-45` and
/// `:60-66` discard it inside a `try` that logs at debug). Carrying the rowid and the
/// evidence count is therefore the minimum that a test — and a future log line — can
/// assert, and it is what the mail lane's `{"indexed": n}` shape will need.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stored {
    /// v1 `contact.py:44-48` (no active row at all) or `:51-54` (an active row whose
    /// value disagrees): a FRESH row, `first_seen_at` and `last_confirmed_at` both
    /// now, `evidence_count` from the DDL default of 1. The second case is the
    /// non-superseding one — the old row stays active and the key ends up with two
    /// active rows, which is what pins the flip-flop in `models/contact.rs`.
    Inserted {
        /// The new rowid: v1's `cursor.lastrowid` (`model.py:112`).
        id: i64,
    },
    /// v1 `contact.py:49-50` → `data_graph.py:136-144`: the row that was already there
    /// was confirmed again.
    Reinforced {
        id: i64,
        /// `evidence_count` AFTER the increment (`:138`), which is the value the
        /// `log2(count + 1)` divisor at `:139` used.
        evidence_count: i64,
    },
}

/// v1 `DataGraphRow` (`data_graph.py:19`) — the shared shell: the write that posts, the
/// write that does not, and the two reads — bound to one [`GraphKind`].
///
/// # The order of a posted insert, and why it is not negotiable
///
/// v1 runs `Model.save()`'s INSERT, then the queue hand-off (`data_graph.py:63-68` →
/// `:70-78`), then — in the worker, in one connection at
/// `search_expander_service.py:145-146` — the `UPDATE … indexed_at = …` (`:161-164`),
/// then the `'delete'` command for the previous posting **only if** `indexed_at` was
/// already set (`:168-169`), then `INSERT INTO data_graph_fts` (`:170-177`). Here those
/// three statements are three calls on the [`GraphRows`] bridge, issued by
/// [`GraphStore::insert`] and [`GraphStore::reindex`] in exactly that order.
///
/// # There is no v1 atomicity here to get back, and two things not to "fix"
///
/// Measured on 1.4.5 rather than assumed:
///
/// * `/Users/dylangrech/.chalie/app/backend/models/data_graph.py` is **144 lines and
///   contains the word `transaction` zero times.**
///   `/Users/dylangrech/.chalie/app/backend/models/model.py:100-119` — the `save()` it
///   delegates to — is
///   one `connection.execute` INSERT or one UPDATE, no wrapper. **v1's `store()` is a
///   read-modify-write on autocommit. Ours is too, so the window between the lookup and
///   the write is parity, not divergence.** The only `Database.transaction()` in this
///   path is at `search_expander_service.py:145`, and it wraps the *worker's* posting of
///   a row that was committed some time earlier.
/// * `/Users/dylangrech/.chalie/app/backend/schema.sql:388-393` declares six plain
///   `CREATE INDEX` statements over
///   `data_graph` and **no UNIQUE constraint on `(key, kind)`.** So
///   `ON CONFLICT(key, kind) DO UPDATE` is not v1's upsert expressed in one statement —
///   it is an `sqlite3.OperationalError` against v1's own schema, and the ON CONFLICT
///   target has nothing to resolve to. A reader who reaches for it to close the window
///   would be inventing a constraint v1 never had.
///
/// What a collision does instead is what v1 does: **it grows a row.** `active_by_key` is
/// `LIMIT 1` with no ORDER BY (`contact.py:27-31`), so two writers that both read "no
/// active row" both INSERT, both post, and the key ends up with two active rows — which
/// is the same state the flip-flop reaches (P6h/P6i, pinned in `models/contact.rs`) and
/// is pinned here at
/// [`a_lost_update_leaves_two_active_rows_because_v1_has_nothing_to_refuse`]. Not an
/// error, not a silent overwrite.
///
/// What v1 has that this seam cannot offer is one connection spanning the stamp, the
/// `'delete'` and the posting INSERT: if the posting fails, the stamp has still landed.
/// A `GraphRows` implementation is free to keep a transaction open across calls — the
/// trait is sync and sequential, so the statements arrive in order on one handle — and
/// that is a decision for the registration bridge, outside this file. Recorded here so
/// the choice is visible from the seam; it is not a gap against v1, whose stamp and
/// posting are already separated by a queue hand-off (`data_graph.py:70-78`) and can
/// fail independently of each other.
///
/// The `prior_indexed is not None` guard at `:168` is load-bearing, not tidiness.
/// Measured against the interpreter's own SQLite (`fts_delete_scenarios.py`, python
/// 3.11.14 / sqlite 3.53.3, on an external-content table built to v1's exact DDL):
/// deleting a posting that is not there raises `sqlite3.DatabaseError: database disk
/// image is malformed` and leaves the index unreadable (`A18`). A delete handed values
/// that do NOT match the posting is harmless by comparison — it still removes the row
/// and `PRAGMA integrity_check` answers `ok` (`A17`) — which is why v1's habit of
/// reading the delete values from the base table (`:152-158`) rather than from the
/// index cannot corrupt anything, and why this port may pass the row it has in hand.
pub struct GraphStore {
    rows: Arc<dyn GraphRows>,
    kind: Arc<dyn GraphKind>,
    registry: KindRegistry,
}

impl GraphStore {
    /// Bind a kind to a storage bridge, and register the kind as v1's
    /// `__init_subclass__` would (`data_graph.py:57-61` → `register_kind`,
    /// `search_config.py:33-34`). The registry this builds therefore holds exactly one
    /// kind, which is the whole of what this lane asks of it.
    pub fn new(rows: Arc<dyn GraphRows>, kind: Arc<dyn GraphKind>) -> Self {
        let name = kind.kind();
        let config = kind.search_config();
        let mut registry = KindRegistry::default();
        registry.register(name, config);
        Self {
            rows,
            kind,
            registry,
        }
    }

    /// The same, for a caller that already owns an app-wide registry — the shape
    /// v1's process-global `_REGISTRY` (`search_config.py:30`) actually has. A kind
    /// absent from that registry is a kind whose postings must not be written, which
    /// is the guard at `search_expander_service.py:138-143` and the reason the live
    /// 1.4.5 database holds `data_graph` rows of kind `user_specific` with
    /// `indexed_at` NULL and no posting at all.
    pub fn with_registry(
        rows: Arc<dyn GraphRows>,
        kind: Arc<dyn GraphKind>,
        registry: KindRegistry,
    ) -> Self {
        Self {
            rows,
            kind,
            registry,
        }
    }

    /// The bound kind — v1's `cls.KIND`, needed by any read that v1 spells on a
    /// subclass rather than on the shell.
    pub fn kind(&self) -> &'static str {
        self.kind.kind()
    }

    /// The statement-level store this shell writes through.
    pub fn rows(&self) -> &dyn GraphRows {
        self.rows.as_ref()
    }

    /// The kinds this lane considers searchable.
    pub fn registry(&self) -> &KindRegistry {
        &self.registry
    }

    /// v1's two index guards in one question: `_sync_search_index`'s
    /// `if self.__search__ is None: return` (`data_graph.py:71-72`) and the worker's
    /// `if config.kind_column and not is_searchable(kind)`
    /// (`search_expander_service.py:138-143`). Both answer the same way for a kind this
    /// shell registered itself, and differently for a row this shell reads but did not
    /// register — which is why the registry is consulted and not assumed.
    pub fn postable(&self) -> Option<&'static SearchConfig> {
        let config = self.kind.search_config()?;
        self.registry
            .is_searchable(self.kind.kind())
            .then_some(config)
    }

    /// The one question that decides whether an index REMOVAL is legal: does this row
    /// have a posting that could still exist?
    ///
    /// It is a question about a column, not about the index, and that is deliberate —
    /// there is no cheap way to ask FTS5. `SELECT … FROM data_graph_fts WHERE rowid = ?`
    /// on an external-content table reads the BASE row, not the index, so it answers for
    /// every content row whether or not it was ever posted (`A20`-`A23`); a `MATCH` for
    /// a term the row holds is the only truthful read, and that is not a probe, it is a
    /// query. So v1's freshness column is the membership record — `indexed_at` is what
    /// the expander's own `heal_where` reads
    /// (`search_expander_service.py:84-99`, `:168`) — and `NULL` means no posting.
    ///
    /// The reason this deserves a name and a guard is the cost of getting it wrong:
    /// an `unpost` for a rowid with nothing left is not a no-op, it is
    /// `database disk image is malformed` (`A35`, measured on the shipped
    /// interpreter's SQLite 3.53.3). Every other method in this file can at worst give
    /// a wrong answer. This one can destroy the index, so the deciding layer owns the
    /// check and a test pins the call count at zero.
    pub fn posted(&self, row: &GraphRow) -> bool {
        self.postable().is_some() && row.indexed_at.is_some()
    }

    /// v1 `save()` on a row that had no id (`data_graph.py:63-68`), plus the three
    /// statements the expander worker would have run for it afterwards
    /// (`search_expander_service.py:161-177`), in that order.
    ///
    /// `first_seen_at` and `last_confirmed_at` both get `now` and nothing else —
    /// `contact.py:47` passes the same string twice, and `last_accessed_at` is left out
    /// of the insert entirely, so the DDL's NULL stands until the first
    /// [`GraphStore::reinforce`] (`data_graph.py:144`).
    pub fn insert(
        &self,
        key: &str,
        value: Option<&str>,
        source: Option<&str>,
        now: Timestamp,
    ) -> Result<i64, String> {
        let draft = GraphDraft {
            kind: self.kind.kind().to_string(),
            key: key.to_string(),
            value: value.map(str::to_string),
            source: source.map(str::to_string),
            first_seen_at: now,
            last_confirmed_at: now,
        };
        // One seam call for the INSERT plus its posting, so the bridge can put both
        // sides of v1's write on one connection in one transaction. The default
        // implementation issues them in v1's order, which is why the recorded statement
        // sequence — insert, stamp, post — is unchanged.
        self.rows.save_posted(&draft, self.postable(), now)
    }

    /// v1 `reinforce()` (`data_graph.py:136-144`): the arithmetic
    /// ([`GraphRow::reinforce_at`]) then `save()`'s UPDATE.
    ///
    /// No stamp, no posting: `_sync_search_index` is reached only `if is_insert`
    /// (`:66-68`), which was proved against the shipped interpreter by spying the
    /// module-level `enqueue` (`expander_probes.py` Q1a answers
    /// `[('data_graph', 1)]` for the first store and Q8 answers `[]` for a same-value
    /// store). It could not invalidate anything anyway: `fts_columns` is
    /// key/value/kind (`search_config.py:23`) and reinforce touches none of them.
    pub fn reinforce(&self, row: &mut GraphRow, now: Timestamp) -> Result<(), String> {
        row.reinforce_at(now);
        self.rows.confirm(row)
    }

    /// The lookup v1's `active_by_key` performs (`contact.py:27-31`) — `kind`, `key`,
    /// `active = 1`, `LIMIT 1`, and deliberately no `deleted_at` filter and no
    /// `ORDER BY`, which is v1's text as captured under a recording connection
    /// (`contact_index_probes.py` P1b).
    pub fn active_by_key(&self, key: &str) -> Result<Option<GraphRow>, String> {
        self.rows.active_by_key(self.kind.kind(), key)
    }

    /// v1 `live(kind).order_by("key ASC").limit(n)` (`data_graph.py:93-96`, called at
    /// `carddav_handler.py:204` and `abilities/contacts.py:107`). `kind` is optional
    /// because v1's is (`:94`): `None` means the bound kind, and an explicit kind is how
    /// a caller reads a neighbour's rows — the one place v1's class-bound read escapes
    /// its own `KIND`.
    ///
    /// This is the only read that sees a row before it has been posted, and the only
    /// one that answers at all when the FTS index is empty (`expander_probes.py` Q8:
    /// `search()` returned `[]` for a row that `live()` returned).
    pub fn live(&self, kind: Option<&str>, limit: usize) -> Result<Vec<GraphRow>, String> {
        self.rows
            .live(kind.unwrap_or_else(|| self.kind.kind()), limit)
    }

    /// v1 `search(query, k)` (`data_graph.py:98-117`): build the terms, and if there
    /// are none, answer `[]` without touching a connection (`:102-103`).
    ///
    /// Non-fatal twice over, as v1 is. A blank or punctuation-only query issues no SQL
    /// at all — [`fts_terms`] answers `None` — because a raw `MATCH ''` is a syntax
    /// error on the shipped interpreter (`contact_index_probes.py` P3d:
    /// `fts5: syntax error near ""`). And a failed statement is an empty answer, not an
    /// error, because v1 wraps the whole leg in `except Exception` and logs at debug
    /// (`:114-118`).
    ///
    /// The `k` in v1's signature is positional and unnamed at the only call site
    /// (`contact_resolver.py:92`), so the LIMIT is the whole of its meaning here:
    /// SQLite's rank order decides which rows survive it.
    pub fn search(&self, query: &str, limit: usize) -> Vec<GraphRow> {
        let Some(terms) = fts_terms(query) else {
            return Vec::new();
        };
        match self.rows.fts(self.kind.kind(), &terms, limit) {
            Ok(rows) => rows,
            Err(reason) => {
                // v1's `logger.debug("[DATA GRAPH] FTS search failed (non-fatal) …",
                // exc_info=True)` (`:115-117`), on the channel this crate reports on.
                laravel::report(laravel::Error::msg(format!(
                    "[DATA GRAPH] FTS search failed (non-fatal) for kind={}: {reason}",
                    self.kind.kind()
                )));
                Vec::new()
            }
        }
    }

    /// v1 `_mark_indexed` (`search_expander_service.py:148-179`) for a row that is
    /// already in the base table: stamp `now`, drop the previous posting only if there was
    /// one, write the new one. This is the worker's re-post path and the self-heal
    /// scan's (`:84-99`), not the insert path.
    ///
    /// `row` is the base row as it stands at the moment of the re-post: v1 reads it
    /// back from the base table (`search_expander_service.py:129-136`, `:152-158`) and
    /// uses what it finds for BOTH the delete and the insert, so a caller that has no
    /// row must not call this at all — v1's two `if row is None: return` guards
    /// (`:133-135`, `:156-157`) skip the stamp as well as the posting.
    ///
    /// The `indexed_at` test is v1's `if prior_indexed is not None` (`:168`), and it is
    /// not decoration: a second `'delete'` command for a rowid that has none left
    /// raises `database disk image is malformed` (`A35`), so a caller must know a
    /// posting exists before asking for its removal.
    pub fn reindex(&self, row: &GraphRow, now: Timestamp) -> Result<(), String> {
        let Some(config) = self.postable() else {
            return Ok(());
        };
        // One seam call = v1's whole `_mark_indexed`, guard included: `posted()` IS
        // v1's `if prior_indexed is not None` (`search_expander_service.py:168`), and
        // asking it here rather than reading the column inline keeps one definition of
        // "a posting exists" for the whole lane.
        let drop_prior = self.posted(row);
        self.rows
            .repost(row.id, config, &row.posting_values(config), drop_prior, now)
    }

    /// v1 `_purge_search_index` (`data_graph.py:81-90`) → `fts5_external_delete`
    /// (`services/_fts_delete.py:19-39`): remove the posting with the values that were
    /// posted, and nothing else.
    ///
    /// Its only caller in the shipped tree is a migration
    /// (`migrations/migration_015_purge_document_data_graph_rows.py:39`), and its
    /// measured consequence is worth stating because it looks like a bug and is not one
    /// (`expander_probes.py` Q6a/Q6b): the row disappears from `search()` while
    /// `live()` still returns it, because a purge touches the posting and never the
    /// base row. Nothing in the contact lane sets `deleted_at` or `active = 0`.
    ///
    /// # The guard v1 does not need and this port cannot do without
    ///
    /// v1 calls `fts5_external_delete` unconditionally. It can, because that function
    /// swallows everything: the `'delete'` command and its fallback `DELETE` are both in
    /// `try`/`except` (`_fts_delete.py:30-39`), so a delete for a rowid with no posting
    /// ends as a `logger.warning` and the migration carries on. My seam has no exception
    /// to swallow — `unpost` returns `Result` and the caller sees it — so a port that
    /// copied v1's shape would be asking SQLite to corrupt an index for a row that was
    /// never indexed (`A35`). Two consequences, both tested here rather than assumed:
    ///
    /// * a row that was **never posted** (`indexed_at IS NULL`) issues ZERO `unpost`;
    /// * a row that was posted and purged **once** issues exactly one `unpost`, and its
    ///   stamp is cleared in the handle as part of the purge, so a second purge of the
    ///   same handle is silent. Without that clear, `posted()` would keep saying yes to
    ///   a posting that no longer exists — which is precisely the double-delete this
    ///   guard exists to prevent.
    ///
    /// Clearing `indexed_at` on the in-memory row touches no SQL: the purge never writes
    /// the base table, per v1. A caller that RE-READS the row gets the stored stamp back
    /// and could still ask twice; that is v1's own exposure (its only purge caller
    /// deletes the base row immediately after, migration `:39-41`), and it is recorded as
    /// `D-PG-2` rather than papered over.
    pub fn purge(&self, row: &mut GraphRow) -> Result<(), String> {
        if !self.posted(row) {
            return Ok(());
        }
        let Some(config) = self.postable() else {
            return Ok(());
        };
        self.rows
            .unpost(row.id, config, &row.posting_values(config))?;
        row.indexed_at = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn moment(offset_seconds: i64) -> Timestamp {
        Timestamp::constant(1_765_000_000 + offset_seconds, 0)
    }

    fn row(value: Option<&str>) -> GraphRow {
        GraphRow {
            id: 4,
            kind: "contact".to_string(),
            key: "contact:ann@example.com".to_string(),
            value: value.map(str::to_string),
            storage_strength: 0.5,
            retrieval_weight: 1.0,
            evidence_count: 1,
            first_seen_at: moment(0),
            last_confirmed_at: moment(0),
            last_accessed_at: None,
            source: Some("imap".to_string()),
            deleted_at: None,
            active: true,
            indexed_at: None,
        }
    }

    #[test]
    fn the_declared_footprint_matches_v1s_constant() {
        // contracts/search_config.py:20-26, including the non-default heal_where.
        assert_eq!(DATA_GRAPH_SEARCH.base_table, "data_graph");
        assert_eq!(DATA_GRAPH_SEARCH.fts_table, "data_graph_fts");
        assert_eq!(DATA_GRAPH_SEARCH.fts_columns, ["key", "value", "kind"]);
        assert_eq!(DATA_GRAPH_SEARCH.text_columns, ["key", "value"]);
        assert_eq!(DATA_GRAPH_SEARCH.kind_column, Some("kind"));
        assert_eq!(DATA_GRAPH_SEARCH.indexed_column, "indexed_at");
        assert_eq!(
            DATA_GRAPH_SEARCH.heal_where,
            "deleted_at IS NULL AND active = 1"
        );
    }

    #[test]
    fn a_kind_is_searchable_only_when_it_carries_a_config() {
        // search_config.py:33-38. `register_kind(kind, None)` is a real call meaning
        // "registered, not searchable", which is NOT the same as being absent.
        let mut registry = KindRegistry::default();
        assert!(!registry.is_searchable("contact"));
        registry.register("contact", Some(&DATA_GRAPH_SEARCH));
        assert!(registry.is_searchable("contact"));
        assert_eq!(
            registry
                .config_for("contact")
                .map(|config| config.fts_table),
            Some("data_graph_fts")
        );
        registry.register("user_specific", None);
        assert!(!registry.is_searchable("user_specific"));
        assert!(registry.config_for("user_specific").is_none());
        assert!(!registry.is_searchable("nothing_at_all"));
    }

    #[test]
    fn the_term_builder_is_v1s_as_the_shipped_interpreter_answered_it() {
        // Every expected string is the printed `repr` from contact_index_probes.py
        // P2, run on /Users/dylangrech/.chalie/venv/bin/python 3.11.14.
        assert_eq!(fts_terms(""), None);
        assert_eq!(fts_terms("   "), None);
        assert_eq!(fts_terms("!!!"), None);
        assert_eq!(fts_terms("***  "), None);
        assert_eq!(fts_terms("ann").as_deref(), Some("\"ann\"*"));
        assert_eq!(
            fts_terms("Ann Grech").as_deref(),
            Some("\"Ann\"* OR \"Grech\"*")
        );
        assert_eq!(
            fts_terms("ann@example.com").as_deref(),
            Some("\"ann\"* OR \"example\"* OR \"com\"*")
        );
        assert_eq!(
            fts_terms("O'Brien").as_deref(),
            Some("\"O\"* OR \"Brien\"*")
        );
        assert_eq!(
            fts_terms("José Álvarez").as_deref(),
            Some("\"José\"* OR \"Álvarez\"*")
        );
        assert_eq!(fts_terms("a  b").as_deref(), Some("\"a\"* OR \"b\"*"));
        assert_eq!(fts_terms("137.0").as_deref(), Some("\"137\"* OR \"0\"*"));
        assert_eq!(fts_terms("-dash").as_deref(), Some("\"dash\"*"));
        assert_eq!(
            fts_terms("running  shoes").as_deref(),
            Some("\"running\"* OR \"shoes\"*")
        );
        assert_eq!(fts_terms("é").as_deref(), Some("\"é\"*"));
        assert_eq!(
            fts_terms("tabletennis").as_deref(),
            Some("\"tabletennis\"*")
        );
    }

    #[test]
    fn a_blank_or_punctuation_query_issues_no_sql_at_all() {
        // data_graph.py:102-103. P3d proved why: `MATCH ''` is an fts5 syntax error,
        // and carddav.rs:333-338 (D7) needs the caller on the scan leg instead.
        assert!(fts_terms("").is_none());
        assert!(fts_terms("   ").is_none());
        assert!(fts_terms("...").is_none());
        assert!(fts_terms("?!?!").is_none());
        // P3e: a quoted empty term WOULD be accepted by SQLite, so the early return
        // is what preserves v1's shape here — not the tokenizer's tolerance.
        assert!(fts_terms("\"\"").is_none());
    }

    #[test]
    fn underscore_survives_and_everything_that_is_not_a_word_splits_the_term() {
        // wordclass_probe.py: `_` is `\w` in Python and kept here too; NBSP and a
        // right single quote are separators, and Python's `\w` keeps the accented
        // letters the two probes both retain.
        assert_eq!(fts_terms("a_b").as_deref(), Some("\"a_b\"*"));
        assert_eq!(fts_terms("a\u{a0}b").as_deref(), Some("\"a\"* OR \"b\"*"));
        assert_eq!(
            fts_terms("ann\u{2019}grech").as_deref(),
            Some("\"ann\"* OR \"grech\"*")
        );
    }

    #[test]
    fn the_fold_rule_is_trim_then_lowercase() {
        // contact.py:49. P6e measured that " ZED " reinforces the row held as "Zed".
        assert_eq!(fold_value(Some("  ZED  ")), "zed");
        assert_eq!(fold_value(Some("")), "");
        assert_eq!(fold_value(None), "");
        assert_eq!(fold_value(Some("\tAnn F.\n")), "ann f.");
        assert_eq!(row(Some("  Zed  ")).folded_value(), "zed");
        assert_eq!(row(None).folded_value(), "");
    }

    #[test]
    fn reinforcing_matches_the_shipped_interpreters_arithmetic() {
        let mut seen = row(Some("Zed"));
        seen.reinforce_at(moment(7));
        // P6d: 0.5315464876785729 == 0.5 + 0.05/log2(3), on the incremented count.
        assert_eq!(seen.evidence_count, 2);
        assert!((seen.storage_strength - 0.531_546_487_678_572_9).abs() < f64::EPSILON);
        assert_eq!(seen.retrieval_weight, 1.0);
        assert_eq!(seen.last_confirmed_at, moment(7));
        assert_eq!(seen.last_accessed_at, Some(moment(7)));
        assert_eq!(seen.first_seen_at, moment(0));
        assert_eq!(seen.key, "contact:ann@example.com");
    }

    #[test]
    fn the_boost_shrinks_and_storage_strength_never_passes_one() {
        // data_graph.py:139-141: boost = 0.05/log2(n+1) with n already incremented, so
        // each sighting adds less; the `min` caps the sum.
        let mut capped = row(Some("Zed"));
        capped.storage_strength = 0.999;
        capped.reinforce_at(moment(1));
        assert!((capped.storage_strength - 1.0).abs() < f64::EPSILON);
        let mut lean = row(Some("Zed"));
        lean.storage_strength = 0.0;
        lean.evidence_count = 1_000_000;
        lean.reinforce_at(moment(2));
        let expected = 0.05_f64 / (1_000_002.0_f64).log2();
        assert!((lean.storage_strength - expected).abs() < f64::EPSILON);
        assert_eq!(lean.evidence_count, 1_000_001);
    }

    #[test]
    fn retrieval_weight_is_reset_not_raised() {
        // :142 assigns 1.0, so a row that had drifted below lands on exactly 1.0.
        let mut seen = row(Some("Zed"));
        seen.retrieval_weight = 0.25;
        seen.reinforce_at(moment(3));
        assert_eq!(seen.retrieval_weight, 1.0);
    }

    #[test]
    fn a_null_value_posts_as_empty_text_and_still_carries_key_and_kind() {
        // search_expander_service.py:172 (`or ''`), probed at Q7a: the NULL-valued row
        // was posted with empty text and `search('novalue')` still found the key leg.
        let draft = GraphDraft {
            kind: "contact".to_string(),
            key: "contact:novalue@x.example".to_string(),
            value: None,
            source: None,
            first_seen_at: moment(0),
            last_confirmed_at: moment(0),
        };
        assert_eq!(
            draft.posting_values(&DATA_GRAPH_SEARCH),
            ["contact:novalue@x.example", "", "contact"]
        );
        let mut stored = row(None);
        stored.value = Some("Ann".to_string());
        assert_eq!(
            stored.posting_values(&DATA_GRAPH_SEARCH),
            ["contact:ann@example.com", "Ann", "contact"]
        );
        stored.value = Some(String::new());
        assert_eq!(stored.posting_values(&DATA_GRAPH_SEARCH)[1], "");
        assert_eq!(draft.posting_values(&DATA_GRAPH_SEARCH).len(), 3);
    }

    #[test]
    fn the_quoted_statements_are_v1s_captured_text() {
        // Character-for-character against what the recording connection printed at
        // P1a/P1b/P1c, and against data_graph.py:102-116 for the FTS leg.
        assert_eq!(
            ACTIVE_BY_KEY_SQL,
            "SELECT * FROM data_graph WHERE kind = ? AND key = ? AND active = 1 LIMIT 1"
        );
        assert_eq!(
            LIVE_SQL,
            "SELECT * FROM data_graph WHERE kind = ? AND active = 1 AND deleted_at IS NULL \
             ORDER BY key ASC LIMIT ?"
        );
        assert_eq!(
            FTS_SEARCH_SQL,
            "SELECT d.* FROM data_graph_fts JOIN data_graph d ON d.rowid = data_graph_fts.rowid \
             WHERE data_graph_fts MATCH ? AND d.kind = ? AND d.active = 1 \
             AND d.deleted_at IS NULL ORDER BY data_graph_fts.rank LIMIT ?"
        );
        // The one statement in this file that is deliberately NOT v1's text. v1 writes
        // `search_expander_service.py:161-164`'s `datetime('now')`; v2 binds the
        // caller's Timestamp so the column holds a single, self-ordering form. The
        // rest of this test is verbatim.
        assert_eq!(
            MARK_INDEXED_SQL,
            "UPDATE data_graph SET indexed_at = ? WHERE rowid = ?"
        );
        assert_eq!(
            FTS_POST_SQL,
            "INSERT INTO data_graph_fts(rowid, key, value, kind) VALUES (?, ?, ?, ?)"
        );
        assert_eq!(
            FTS_DELETE_SQL,
            "INSERT INTO data_graph_fts(data_graph_fts, rowid, key, value, kind) \
             VALUES('delete', ?, ?, ?, ?)"
        );
        assert_eq!(
            FTS_FALLBACK_SQL,
            "DELETE FROM data_graph_fts WHERE rowid = ?"
        );
    }

    /// The kind [`posted_store`] binds to. Named ContactTestKind, not the real
    /// `contact::ContactKind`, because this module must not depend on the layer above it. `contact` because it is the only kind this
    /// lane writes, and `GraphKind::search_config`'s default is v1's `__search__ =
    /// DATA_GRAPH_SEARCH` (`data_graph.py:53`), so a store through it posts.
    struct ContactTestKind;

    impl GraphKind for ContactTestKind {
        fn kind(&self) -> &'static str {
            "contact"
        }
    }

    /// A [`GraphStore`] over the shared in-memory bridge, plus the bridge, so a test can
    /// read the row and posting state the seam left behind rather than trusting the
    /// return value.
    fn posted_store() -> (GraphStore, Arc<fixture::MemoryGraphRows>) {
        let rows = Arc::new(fixture::MemoryGraphRows::default());
        let graph = GraphStore::new(
            Arc::clone(&rows) as Arc<dyn GraphRows>,
            Arc::new(ContactTestKind),
        );
        (graph, rows)
    }

    #[test]
    fn a_lost_update_leaves_two_active_rows_because_v1_has_nothing_to_refuse() {
        // Parity, not a gap, and this is the claim the transaction note used to get
        // wrong. Measured on 1.4.5: `models/data_graph.py` is 144 lines with zero
        // occurrences of the word `transaction`, `models/model.py:100-120` is one bare
        // `connection.execute` with no wrapper, and `schema.sql:388-393` declares six
        // plain `CREATE INDEX` statements with **no UNIQUE on `(key, kind)`** for an
        // `ON CONFLICT` to resolve against. Two writers that both read "no active row"
        // therefore both INSERT, here exactly as there.
        let (graph, rows) = posted_store();
        let first = graph
            .insert(
                "contact:ann@example.com",
                Some("Ann Ada"),
                Some("imap"),
                moment(0),
            )
            .expect("first writer's save");
        let second = graph
            .insert(
                "contact:ann@example.com",
                Some("Ann Ada"),
                Some("caldav"),
                moment(30),
            )
            .expect("second writer's save — nothing refuses it");
        assert_ne!(
            first, second,
            "no merge, because v1 has no constraint to merge on"
        );
        let twins: Vec<GraphRow> = rows
            .rows()
            .into_iter()
            .filter(|row| row.key == "contact:ann@example.com")
            .collect();
        assert_eq!(
            twins.len(),
            2,
            "the collision grows a row, as P6h and P6i measured"
        );
        assert!(
            twins.iter().all(|row| row.active),
            "and both rows stay active — nothing here demotes the loser"
        );
        // The read that started the race still answers the OLDEST row, because
        // `active_by_key` is `LIMIT 1` with no ORDER BY (`contact.py:27-31`): a lost
        // update does not silently adopt the newer spelling.
        let winner = graph
            .active_by_key("contact:ann@example.com")
            .expect("the read is non-fatal")
            .expect("a row");
        assert_eq!(winner.id, first);
        // And the FTS leg returns BOTH duplicates, which is what the flip-flop costs the
        // reader: v1 collapses nothing (`data_graph.py:98-117` has no GROUP BY).
        assert_eq!(
            graph
                .search("Ann", 10)
                .iter()
                .map(|row| row.id)
                .collect::<Vec<i64>>(),
            vec![first, second],
            "search answers every duplicate, in posting order"
        );
    }

    #[test]
    fn a_purged_posting_frees_the_limit_slot_a_stale_one_was_holding() {
        // The symmetry this lane owes v1's retired queue. v1's JOIN filters
        // `d.active = 1 AND d.deleted_at IS NULL` (`data_graph.py:105-109`), so a stale
        // posting can never return a *wrong* row — but it sits in the index, and with a
        // LIMIT it displaces a real hit. Two assertions, in that order.
        let (graph, rows) = posted_store();
        let zed = graph
            .insert(
                "contact:zed@example.com",
                Some("Zed"),
                Some("imap"),
                moment(0),
            )
            .expect("zed");
        let ann = graph
            .insert(
                "contact:ann@example.com",
                Some("Zed"),
                Some("imap"),
                moment(1),
            )
            .expect("ann, whose value also matches");
        assert_eq!(
            graph
                .search("zed", 1)
                .iter()
                .map(|row| row.id)
                .collect::<Vec<i64>>(),
            vec![zed],
            "the first posting takes the one slot"
        );
        // Demote Zed's row the way a consolidation would. Its posting is still there.
        rows.set_active(zed, false);
        let page = graph.search("zed", 1);
        assert_eq!(
            page.iter().map(|row| row.id).collect::<Vec<i64>>(),
            vec![ann],
            "the stale posting neither answers nor crowds the real hit out"
        );
        // The removal itself: one `'delete'` command, and it carries the values the
        // posting was built from (`_fts_delete.py:23-24`), not the row's current state.
        let mut stale = rows
            .rows()
            .into_iter()
            .find(|row| row.id == zed)
            .expect("the demoted row is still in the base table");
        graph.purge(&mut stale).expect("purge");
        assert_eq!(
            rows.drops().len(),
            1,
            "exactly one delete command — a second for the same rowid is what `A35` corrupts"
        );
        assert_eq!(
            rows.drops()[0].values,
            vec![
                "contact:zed@example.com".to_string(),
                "Zed".to_string(),
                "contact".to_string()
            ],
            "in `fts_columns` order: key, value, kind"
        );
        assert_eq!(
            rows.postings()
                .iter()
                .map(|posted| posted.rowid)
                .collect::<Vec<i64>>(),
            vec![ann],
            "and the index now holds only the live row's posting"
        );
    }

    #[test]
    fn a_null_valued_row_is_unposted_with_the_empty_text_it_was_posted_with() {
        // The sharp edge of the same rule. `search_expander_service.py:172` folds
        // `None` to `""` on the way INTO the index, so the `'delete'` has to say `""`
        // too; hand it the row's NULL and the posting outlives the row. Reachable, not
        // academic: P6h leaves the OLD row's posting live on a contradicting insert.
        let (graph, rows) = posted_store();
        let id = graph
            .insert("contact:quiet@example.com", None, Some("imap"), moment(0))
            .expect("a valueless contact");
        let posted = rows.postings().first().expect("one posting").values.clone();
        assert_eq!(posted[1], "", "the NULL was posted as empty text");
        let mut row = rows
            .rows()
            .into_iter()
            .find(|row| row.id == id)
            .expect("the row");
        assert_eq!(row.value, None, "while the base row kept its NULL");
        graph.purge(&mut row).expect("purge the NULL-valued row");
        assert_eq!(
            rows.drops().first().expect("one delete").values,
            posted,
            "so the delete asks for exactly what the insert wrote"
        );
        assert!(
            rows.postings().is_empty(),
            "and nothing is stranded in the index"
        );
    }

    /// The corruption guard, pinned at the layer that DECIDES.
    ///
    /// `A35` is the only failure in this lane that damages the database instead of
    /// misreading it: an FTS5 `'delete'` command for a rowid with nothing left answers
    /// `database disk image is malformed`, measured on the shipped interpreter's SQLite
    /// 3.53.3. So the assertion below is a CALL COUNT, never an `Ok` — an `Ok` from a
    /// fake proves the fake was polite, while zero recorded `unpost` calls proves the
    /// statement was never asked for.
    #[test]
    fn a_purge_of_a_never_posted_row_asks_for_no_delete_at_all() {
        // Two ways a row can exist with no posting, and only the second is caught by the
        // kind being unsearchable:
        //
        // (1) a kind registered but NOT searchable posts nothing (`data_graph.py:71-72`);
        //     the live 1.4.5 database holds exactly those rows for kind `user_specific`,
        //     `indexed_at` NULL and no posting;
        // (2) a row that reached the base table without this lane ever posting it —
        //     another vertical, a migration, an earlier release. That is why the self-heal
        //     scan exists at all (`search_expander_service.py:84-99`).
        //
        // Case (2) is what `posted()` is FOR: the store there is fully searchable, so
        // `postable()` says go and only the freshness column says there is nothing to
        // delete. v1 asks anyway and swallows the answer (`_fts_delete.py:30-39`).
        let (graph, rows) = posted_store();
        assert!(graph.postable().is_some(), "this kind IS searchable");
        let id = rows
            .insert(&GraphDraft {
                kind: "contact".to_string(),
                key: "contact:never@example.com".to_string(),
                value: Some("Never".to_string()),
                source: None,
                first_seen_at: moment(0),
                last_confirmed_at: moment(0),
            })
            .expect("a row planted by someone else, never posted");
        assert!(rows.postings().is_empty(), "the index has nothing for it");
        let mut row = rows
            .rows()
            .into_iter()
            .find(|stored| stored.id == id)
            .expect("the planted row");
        assert!(row.indexed_at.is_none(), "and its freshness column is NULL");
        assert!(!graph.posted(&row), "so the deciding function says no");
        graph
            .purge(&mut row)
            .expect("purging an unposted row is not an error");
        assert_eq!(
            rows.drops().len(),
            0,
            "and it issued ZERO 'delete' commands — the statement that would have answered `A35`"
        );
        assert_eq!(
            rows.trace()
                .iter()
                .filter(|call| **call == "unpost")
                .count(),
            0,
            "not even a statement was spent on it"
        );
        // (1) the unsearchable kind, silenced from the other direction.
        let quiet = Arc::new(fixture::MemoryGraphRows::default());
        let mut registry = KindRegistry::default();
        registry.register("contact", None);
        let unposted = GraphStore::with_registry(
            Arc::clone(&quiet) as Arc<dyn GraphRows>,
            Arc::new(ContactTestKind),
            registry,
        );
        let id = unposted
            .insert("contact:none@example.com", Some("None"), None, moment(0))
            .expect("the base row is still written");
        assert!(quiet.postings().is_empty(), "and nothing was posted");
        let mut row = quiet
            .rows()
            .into_iter()
            .find(|stored| stored.id == id)
            .expect("the stored row");
        unposted
            .purge(&mut row)
            .expect("purging it is not an error either");
        assert_eq!(quiet.drops().len(), 0, "and again no delete was asked for");
    }

    #[test]
    fn a_second_purge_of_the_same_row_asks_for_nothing_the_first_one_already_deleted() {
        // The exact sequence `A35` punishes, driven through the public path rather than
        // defended inside the fake. Purge once: one delete. Purge the same handle again:
        // silence, because the purge that succeeded cleared the stamp it was gating on.
        let (graph, rows) = posted_store();
        let id = graph
            .insert(
                "contact:ann@example.com",
                Some("Ann"),
                Some("imap"),
                moment(0),
            )
            .expect("store");
        let mut row = rows
            .rows()
            .into_iter()
            .find(|stored| stored.id == id)
            .expect("the stored row");
        assert!(graph.posted(&row), "a fresh row has a posting");
        graph.purge(&mut row).expect("first purge");
        assert_eq!(rows.drops().len(), 1, "one delete command, and one only");
        assert!(
            rows.postings().is_empty(),
            "the index no longer holds the row"
        );
        assert!(
            row.indexed_at.is_none(),
            "and the handle knows the posting is gone"
        );
        let spent = rows.trace().len();
        graph
            .purge(&mut row)
            .expect("a second purge is a no-op, not a failure");
        assert_eq!(
            rows.drops().len(),
            1,
            "so the double delete cannot reach the seam from the deciding layer"
        );
        assert_eq!(
            rows.trace().len(),
            spent,
            "and it costs no statement at all"
        );
    }

    #[test]
    fn a_purge_whose_delete_fails_keeps_the_stamp_so_a_retry_can_still_try() {
        // The exposure no guard can see, recorded as D-PG-2: `indexed_at` is the ONLY
        // membership record available, because a rowid read on an external-content table
        // answers from the BASE row (`A20`-`A23`). So a posting removed behind the port's
        // back still looks posted, and the delete is asked for. What is pinned here is the
        // shape of the outcome: this port REPORTS the refusal where v1 swallows it into a
        // `logger.warning` (`_fts_delete.py:35-39`), and a failed purge leaves the stamp
        // alone, so the caller keeps the claim it made rather than losing it silently.
        let (graph, rows) = posted_store();
        let id = graph
            .insert(
                "contact:ann@example.com",
                Some("Ann"),
                Some("imap"),
                moment(0),
            )
            .expect("store");
        let mut row = rows
            .rows()
            .into_iter()
            .find(|stored| stored.id == id)
            .expect("the stored row");
        rows.forget_posting(id);
        assert!(graph.posted(&row), "the stale flag still says posted");
        let reason = graph
            .purge(&mut row)
            .expect_err("so the delete is asked for, and SQLite refuses it");
        assert_eq!(
            reason, "database disk image is malformed",
            "the refusal is `A35`'s own text, surfaced rather than swallowed"
        );
        assert!(
            row.indexed_at.is_some(),
            "and a failed purge does not clear the stamp"
        );
    }

    /// The seam's ATOMIC unit, pinned three ways.
    ///
    /// 1. The default issues v1's statements in v1's order: stamp
    ///    (`search_expander_service.py:161-164`), the previous posting's `'delete'`
    ///    only where one exists (`:168-169`), then the new posting (`:174-177`).
    /// 2. A fresh row is never `'delete'`d, because v1's `prior_indexed` is NULL for it
    ///    and a second command corrupts the index (`A35`).
    /// 3. An implementor can OVERRIDE it and the override is reached through
    ///    `Arc<dyn GraphRows>`. That is the whole answer to "how does a sync,
    ///    per-statement seam give the bridge a transaction": it does not give one per
    ///    statement, it gives one per unit, and the unit is this method.
    #[test]
    fn the_repost_unit_is_v1s_order_and_overridable_through_the_trait_object() {
        let (graph, rows) = posted_store();
        let id = graph
            .insert(
                "contact:ann@example.com",
                Some("Ann"),
                Some("imap"),
                moment(0),
            )
            .expect("first store");
        assert_eq!(
            rows.trace(),
            ["insert", "stamp", "post"],
            "stamp then post, with no 'delete' for a row v1 has never posted"
        );

        let row = rows
            .rows()
            .into_iter()
            .find(|stored| stored.id == id)
            .expect("the stored row");
        assert!(
            row.indexed_at.is_some(),
            "and the stamp landed as the caller's Timestamp, not SQL's string"
        );

        graph.reindex(&row, moment(10)).expect("re-post it");
        assert_eq!(
            rows.trace()[3..],
            ["stamp", "unpost", "post"],
            "the re-post is v1's trio in v1's order, asked for as ONE seam call"
        );

        let bundled = Arc::new(Bundled::default());
        let graph = GraphStore::new(
            Arc::clone(&bundled) as Arc<dyn GraphRows>,
            Arc::new(ContactTestKind),
        );
        graph
            .insert("contact:zed@example.com", Some("Zed"), None, moment(0))
            .expect("insert through the override");
        assert_eq!(
            bundled.calls(),
            ["insert", "repost"],
            "so a store costs the bridge two round trips, and the transaction is its call to place"
        );
    }

    #[test]
    fn the_insert_and_its_posting_are_one_call_the_bridge_can_override() {
        // The second atomic unit, and the reason `GraphStore::insert` does not call the
        // legs itself. Under the bridge design the caller named this turn — one runtime,
        // a channel per seam call — a pooled connection cannot survive two round trips, so
        // an INSERT in one call and its stamp+post in another can never share a
        // transaction. One method for the pair is the only shape that lets the adapter
        // give `store()` the atomicity v1's worker had for free.
        let paired = Arc::new(Paired::default());
        let graph = GraphStore::new(
            Arc::clone(&paired) as Arc<dyn GraphRows>,
            Arc::new(ContactTestKind),
        );
        let id = graph
            .insert(
                "contact:zed@example.com",
                Some("Zed"),
                Some("carddav"),
                moment(0),
            )
            .expect("insert through the override");
        assert_eq!(
            paired.calls(),
            ["save_posted"],
            "one method, reached by dyn dispatch, with no primitive spoken beside it"
        );
        assert_eq!(
            id, 1,
            "the rowid comes back from the pair, not from a second call"
        );
        assert_eq!(
            paired.postings(),
            1,
            "and the posting happened inside the unit, in v1's order"
        );
    }

    /// The shape of a bridge that puts v1's INSERT and its posting on ONE connection: the
    /// primitives delegate to the honest fixture and are recorded so a test can see them
    /// being skipped, and `save_posted` is overridden — which is the second atomic unit
    /// this seam offers, the one `store()` needs.
    #[derive(Default)]
    struct Paired {
        inner: fixture::MemoryGraphRows,
        calls: Mutex<Vec<String>>,
    }

    impl Paired {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("paired lock").clone()
        }

        fn postings(&self) -> usize {
            self.inner.postings().len()
        }

        fn said(&self, name: &str) {
            self.calls
                .lock()
                .expect("paired lock")
                .push(name.to_string());
        }
    }

    impl GraphRows for Paired {
        fn active_by_key(&self, kind: &str, key: &str) -> Result<Option<GraphRow>, String> {
            self.said("active_by_key");
            self.inner.active_by_key(kind, key)
        }

        fn live(&self, kind: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
            self.said("live");
            self.inner.live(kind, limit)
        }

        fn fts(&self, kind: &str, terms: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
            self.said("fts");
            self.inner.fts(kind, terms, limit)
        }

        fn insert(&self, draft: &GraphDraft) -> Result<i64, String> {
            self.said("insert");
            self.inner.insert(draft)
        }

        fn confirm(&self, row: &GraphRow) -> Result<(), String> {
            self.said("confirm");
            self.inner.confirm(row)
        }

        fn stamp(&self, rowid: i64, at: Timestamp) -> Result<(), String> {
            self.said("stamp");
            self.inner.stamp(rowid, at)
        }

        fn post(&self, rowid: i64, config: &SearchConfig, values: &[String]) -> Result<(), String> {
            self.said("post");
            self.inner.post(rowid, config, values)
        }

        fn unpost(
            &self,
            rowid: i64,
            config: &SearchConfig,
            values: &[String],
        ) -> Result<(), String> {
            self.said("unpost");
            self.inner.unpost(rowid, config, values)
        }

        fn save_posted(
            &self,
            draft: &GraphDraft,
            config: Option<&SearchConfig>,
            at: Timestamp,
        ) -> Result<i64, String> {
            self.said("save_posted");
            self.inner.save_posted(draft, config, at)
        }
    }

    /// The shape a production implementor takes: the trio as one call, and the
    /// per-statement legs never spoken. If [`GraphRows::repost`] were reached through
    /// the default instead of this override, `calls` would show three statements here.
    #[derive(Default)]
    struct Bundled {
        calls: Mutex<Vec<String>>,
    }

    impl Bundled {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("bundled lock").clone()
        }

        fn said(&self, name: &str) {
            self.calls
                .lock()
                .expect("bundled lock")
                .push(name.to_string());
        }
    }

    impl GraphRows for Bundled {
        fn active_by_key(&self, _kind: &str, _key: &str) -> Result<Option<GraphRow>, String> {
            Ok(None)
        }

        fn live(&self, _kind: &str, _limit: usize) -> Result<Vec<GraphRow>, String> {
            Ok(Vec::new())
        }

        fn fts(&self, _kind: &str, _terms: &str, _limit: usize) -> Result<Vec<GraphRow>, String> {
            Ok(Vec::new())
        }

        fn insert(&self, _draft: &GraphDraft) -> Result<i64, String> {
            self.said("insert");
            Ok(1)
        }

        fn confirm(&self, _row: &GraphRow) -> Result<(), String> {
            self.said("confirm");
            Ok(())
        }

        fn stamp(&self, _rowid: i64, _at: Timestamp) -> Result<(), String> {
            self.said("stamp");
            Ok(())
        }

        fn post(
            &self,
            _rowid: i64,
            _config: &SearchConfig,
            _values: &[String],
        ) -> Result<(), String> {
            self.said("post");
            Ok(())
        }

        fn unpost(
            &self,
            _rowid: i64,
            _config: &SearchConfig,
            _values: &[String],
        ) -> Result<(), String> {
            self.said("unpost");
            Ok(())
        }

        fn repost(
            &self,
            _rowid: i64,
            _config: &SearchConfig,
            _values: &[String],
            _drop_prior: bool,
            _at: Timestamp,
        ) -> Result<(), String> {
            self.said("repost");
            Ok(())
        }
    }
}

/// The in-memory [`GraphRows`] this lane's tests run on.
///
/// Shared with `models::contact` and `services::contact_index` so all three see one
/// set of rules. It is test-only by construction: laravel-rust 0.2.0 hands out no
/// synchronous query path (see [`GraphRows`]'s doc), so the production implementor
/// belongs to the registration wave, and a fake that pretends otherwise would be the
/// kind of stub that passes a test suite and dies on a real row.
///
/// It models the two things SQLite actually decides here: a row is invisible to
/// [`GraphRows::fts`] until it has been posted (`A22` — a `MATCH` on a table with no
/// postings answers nothing, even though a plain scan of the same table returns every
/// content row, `A20`-`A23`), and an [`GraphRows::unpost`] for a rowid with no posting
/// raises `database disk image is malformed` (`A35`). The second rule is what makes
/// v1's `if prior_indexed is not None` guard (`search_expander_service.py:168`)
/// testable at all.
#[cfg(test)]
pub mod fixture {
    use super::{GraphDraft, GraphRow, GraphRows, SearchConfig};
    use laravel::time::Timestamp;
    use std::sync::Mutex;

    /// One FTS5 posting: the rowid and the values it was written with.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Posted {
        pub rowid: i64,
        pub values: Vec<String>,
    }

    /// A `GraphRows::unpost` call: the rowid and the values the `'delete'` command was
    /// handed. Recorded so a test can prove the delete carries what the insert did
    /// (ruling: the external-content delete needs the values the posting was BUILT from,
    /// and a NULL value was posted as `""`, `_fts_delete.py:23-24`,
    /// `search_expander_service.py:172`).
    #[derive(Clone, Debug, PartialEq)]
    pub struct Dropped {
        pub rowid: i64,
        pub values: Vec<String>,
    }

    #[derive(Default)]
    struct State {
        next_id: i64,
        rows: Vec<GraphRow>,
        postings: Vec<Posted>,
        drops: Vec<Dropped>,
        statements: Vec<String>,
    }

    #[derive(Default)]
    pub struct MemoryGraphRows {
        state: Mutex<State>,
    }

    impl MemoryGraphRows {
        /// Every statement this lane issued, in order, by kind.
        pub fn trace(&self) -> Vec<String> {
            self.state.lock().expect("fixture lock").statements.clone()
        }

        pub fn rows(&self) -> Vec<GraphRow> {
            self.state.lock().expect("fixture lock").rows.clone()
        }

        pub fn postings(&self) -> Vec<Posted> {
            self.state.lock().expect("fixture lock").postings.clone()
        }

        /// Every `unpost`, in order, with the values it was asked to delete on.
        pub fn drops(&self) -> Vec<Dropped> {
            self.state.lock().expect("fixture lock").drops.clone()
        }

        /// Set `active` on a row. Nothing in this lane writes that column, but v1's
        /// `active = 1` reads it (`contact.py:30`), so a test needs to be able to.
        pub fn set_active(&self, rowid: i64, active: bool) {
            let mut state = self.state.lock().expect("fixture lock");
            if let Some(row) = state.rows.iter_mut().find(|row| row.id == rowid) {
                row.active = active;
            }
        }

        /// Set `deleted_at`, the one column `active_by_key` ignores (`contact.py:29-31`)
        /// and `live` honours (`data_graph.py:95`).
        pub fn set_deleted(&self, rowid: i64, deleted: Option<Timestamp>) {
            let mut state = self.state.lock().expect("fixture lock");
            if let Some(row) = state.rows.iter_mut().find(|row| row.id == rowid) {
                row.deleted_at = deleted;
            }
        }

        /// Forget a posting without issuing the `'delete'` command, which is how an
        /// index that drifted away from its content table looks. Only a `drop` may be
        /// followed by a re-`post`; `A35` is what a second command does.
        pub fn forget_posting(&self, rowid: i64) {
            self.state
                .lock()
                .expect("fixture lock")
                .postings
                .retain(|posted| posted.rowid != rowid);
        }
    }

    /// A posting matches a term if any word of the posted text starts with it, which is
    /// the prefix leg of `"word"*`; stemming (the `porter` half of v1's tokenize,
    /// `schema.sql:388-391`) is not emulated and no test here relies on it.
    fn matches(values: &[String], terms: &str) -> bool {
        let haystack: Vec<String> = values
            .iter()
            .flat_map(|value| value.split(|ch: char| !(ch.is_alphanumeric() || ch == '_')))
            .filter(|word| !word.is_empty())
            .map(|word| word.to_lowercase())
            .collect();
        terms
            .split(" OR ")
            .map(|term| {
                term.trim()
                    // v1's term is `"word"*` (`data_graph.py:101`) — star LAST, quotes
                    // around the word — so the star has to come off first. The other
                    // order leaves `word"` behind, and then no posting ever matches:
                    // the fixture would pass every "no hit" assertion and fail every
                    // "hit" one, which is the worst kind of green.
                    .trim_end_matches('*')
                    .trim_matches('"')
                    .to_lowercase()
            })
            .filter(|term| !term.is_empty())
            .any(|term| haystack.iter().any(|word| word.starts_with(&term)))
    }

    impl GraphRows for MemoryGraphRows {
        fn active_by_key(&self, kind: &str, key: &str) -> Result<Option<GraphRow>, String> {
            self.state
                .lock()
                .expect("fixture lock")
                .statements
                .push("active_by_key".to_string());
            // `LIMIT 1` over rowid order (query.py:180-193): the OLDEST active row,
            // which is what makes the flip-flop in models/contact.rs permanent.
            Ok(self
                .state
                .lock()
                .expect("fixture lock")
                .rows
                .iter()
                .find(|row| row.kind == kind && row.key == key && row.active)
                .cloned())
        }

        fn live(&self, kind: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
            self.state
                .lock()
                .expect("fixture lock")
                .statements
                .push("live".to_string());
            let mut found: Vec<GraphRow> = self
                .state
                .lock()
                .expect("fixture lock")
                .rows
                .iter()
                .filter(|row| row.kind == kind && row.active && row.deleted_at.is_none())
                .cloned()
                .collect();
            found.sort_by(|left, right| left.key.cmp(&right.key));
            found.truncate(limit);
            Ok(found)
        }

        fn fts(&self, kind: &str, terms: &str, limit: usize) -> Result<Vec<GraphRow>, String> {
            self.state
                .lock()
                .expect("fixture lock")
                .statements
                .push("fts".to_string());
            let state = self.state.lock().expect("fixture lock");
            // v1's leg ends `ORDER BY data_graph_fts.rank` (`data_graph.py:110`), which a
            // Vec cannot reproduce. What it can reproduce is the distinction every
            // caller here actually relies on: the MATCH leg answers in posting order
            // and never re-sorts by key the way the `live` scan does. A same-key
            // contradicting store re-posts at the end of the list (the `'delete'` +
            // `INSERT` pair, `search_expander_service.py:168-177`), which is why the
            // newer row leads and why `live`'s `key ASC` would have said the opposite.
            let found = state
                .postings
                .iter()
                .filter(|posted| matches(&posted.values, terms))
                .filter_map(|posted| {
                    state
                        .rows
                        .iter()
                        .find(|row| row.id == posted.rowid)
                        .filter(|row| row.kind == kind && row.active && row.deleted_at.is_none())
                        .cloned()
                })
                .take(limit)
                .collect();
            Ok(found)
        }

        fn insert(&self, draft: &GraphDraft) -> Result<i64, String> {
            let mut state = self.state.lock().expect("fixture lock");
            state.statements.push("insert".to_string());
            state.next_id += 1;
            let id = state.next_id;
            state.rows.push(GraphRow {
                id,
                kind: draft.kind.clone(),
                key: draft.key.clone(),
                value: draft.value.clone(),
                // The DDL defaults, because v1's insert names none of these columns
                // (contact.py:45-48, measured at P6b).
                storage_strength: 0.5,
                retrieval_weight: 1.0,
                evidence_count: 1,
                first_seen_at: draft.first_seen_at,
                last_confirmed_at: draft.last_confirmed_at,
                last_accessed_at: None,
                source: draft.source.clone(),
                deleted_at: None,
                active: true,
                indexed_at: None,
            });
            Ok(id)
        }

        fn confirm(&self, row: &GraphRow) -> Result<(), String> {
            let mut state = self.state.lock().expect("fixture lock");
            state.statements.push("confirm".to_string());
            if let Some(stored) = state.rows.iter_mut().find(|stored| stored.id == row.id) {
                stored.storage_strength = row.storage_strength;
                stored.retrieval_weight = row.retrieval_weight;
                stored.evidence_count = row.evidence_count;
                stored.last_confirmed_at = row.last_confirmed_at;
                stored.last_accessed_at = row.last_accessed_at;
            }
            Ok(())
        }

        fn stamp(&self, rowid: i64, at: Timestamp) -> Result<(), String> {
            let mut state = self.state.lock().expect("fixture lock");
            state.statements.push("stamp".to_string());
            if let Some(row) = state.rows.iter_mut().find(|row| row.id == rowid) {
                // v1 lets SQL write this column (`datetime('now')`); v2 binds the
                // caller's stamp, so the fixture applies the value it was handed.
                row.indexed_at = Some(at);
            }
            Ok(())
        }

        fn post(
            &self,
            rowid: i64,
            _config: &SearchConfig,
            values: &[String],
        ) -> Result<(), String> {
            let mut state = self.state.lock().expect("fixture lock");
            state.statements.push("post".to_string());
            state.postings.retain(|posted| posted.rowid != rowid);
            state.postings.push(Posted {
                rowid,
                values: values.to_vec(),
            });
            Ok(())
        }

        fn unpost(
            &self,
            rowid: i64,
            _config: &SearchConfig,
            values: &[String],
        ) -> Result<(), String> {
            let mut state = self.state.lock().expect("fixture lock");
            state.statements.push("unpost".to_string());
            state.drops.push(Dropped {
                rowid,
                values: values.to_vec(),
            });
            if !state.postings.iter().any(|posted| posted.rowid == rowid) {
                // Measured on the shipped interpreter's SQLite (fts_delete_values2.py
                // A35, fts_delete_scenarios.py A18): a second 'delete' command for a
                // rowid with nothing left raises this and corrupts the index.
                return Err("database disk image is malformed".to_string());
            }
            state.postings.retain(|posted| posted.rowid != rowid);
            Ok(())
        }
    }
}
