//! One `data_graph` row of kind `contact` — v1 `models/contact.py` (54 lines), the
//! passive people-index lane behind IMAP sender indexing and CardDAV contact sync.
//!
//! v1 file, cited throughout by line:
//! `/Users/dylangrech/.chalie/app/backend/models/contact.py` — the app the user runs,
//! version 1.4.5. The same path under `/Users/dylangrech/dev/chalie-v1tip/backend/` is
//! 1.4.3 and under `/Users/dylangrech/dev/chalie-rust/backend/` is 1.4.1; all four files
//! of this lane (`models/contact.py`, `models/data_graph.py`,
//! `services/contact_service.py`, `contracts/search_config.py`) are md5-identical
//! between 1.4.5 and 1.4.3, so the port does not depend on which of the two is read.
//!
//! v1's own header (`contact.py:1-13`) is the contract, and it says three things this
//! file honours literally:
//!
//! * this model is the SOLE home of the *contact* slice of `data_graph` (`:5-6`), so
//!   every statement this lane issues names `kind = 'contact'` and nothing above it does;
//! * contact is **non-superseding** (`:8-11`): a contradicting value inserts a fresh row
//!   rather than demoting the old one. No `valid_from`, no `valid_to`, no `deleted_at`,
//!   no `active = 0` — this file never writes any of those four, and a test asserts it;
//! * contacts carry no decay (`:11-13`) — there is no `decay` method to port, and no TTL
//!   column is read.
//!
//! # The shape of the port
//!
//! v1 gets its behaviour twice over: `ContactRow(DataGraphRow)` inherits the shell
//! (`data_graph.py:19`) and `__init_subclass__` (`:57-61`) turns the `KIND` ClassVar at
//! `contact.py:24` into a search registration. Rust has no inheritance, so the shell
//! lives in [`GraphStore`], the ClassVars live on [`ContactKind`] as a [`GraphKind`] impl,
//! and the registration is the one `register_kind` call in [`GraphStore::new`]. The two
//! methods that were `@classmethod`s on the subclass (`contact.py:26-31`, `:33-54`) are
//! module functions taking the shell they would have received from `cls`.
//!
//! # The name, and why this type is not called `ContactRow`
//!
//! v1's class is `ContactRow` (`contact.py:23`), and the obvious port keeps the name. It
//! cannot: `crate::capabilities::contact_resolver::ContactRow` (`contact_resolver.rs:19`)
//! already owns that name for the two-field `key`/`value` pair the frozen
//! `ContactIndex::search` returns (`:20-22`, `:31`), and that is the type the mail layer
//! reads. The
//! two are nothing alike — one is a kind descriptor holding ClassVars, the other is a
//! tool-response row — but they meet in exactly one file, `services/contact_index.rs`,
//! which imports the DTO and constructs this one. A crate must not carry two meanings for
//! one name, so this type is `ContactKind` and `ContactRow` means only the DTO. Every
//! `ContactRow` string left in this file is a citation of v1's Python class, never a Rust
//! path; `grep -rn 'struct ContactRow' src` answers one hit, in `contact_resolver.rs`.
//!
//! # The one behaviour that is easy to get wrong, and measured
//!
//! `store` answers its own question with `Query.first()` — `LIMIT 1` over rowid order,
//! no `ORDER BY`, no `deleted_at` filter (`contact.py:29-31`; the statement as captured
//! under a recording connection is `contact_index_probes.py` P1b,
//! `SELECT * FROM data_graph WHERE kind = ? AND key = ? AND active = ? LIMIT ?`). Once a
//! key holds two active rows the lookup keeps answering the OLDEST one, and every
//! contradicting value adds a third, fourth, fifth row that no read ever consults. That
//! is v1, not a bug this port fixes. Measured on the shipped interpreter
//! (`/Users/dylangrech/.chalie/venv/bin/python`, 3.11.14, sqlite 3.53.3) in
//! `contact_index_probes.py` P6f/P6h/P6i:
//!
//! ```text
//! P6f contradicting value -> rows: [(4, 'Zed', 3, 1), (5, 'Zed Morris', 1, 1)]
//! P6h store the ORIGINAL value again -> rows: [(4, 'Zed', 4), (5, 'Zed Morris', 1)] | reinforced id: 4
//! P6i flip-flop again -> rows: [(4, 'Zed', 4), (5, 'Zed Morris', 1), (6, 'Zed Morris', 1)] | this store returned id: 6
//! ```
//!
//! Row 5 — which already holds exactly the value being stored — is never noticed.
//! Ping-ponging two spellings of one name grows one row per flip forever, and the FTS
//! index keeps a posting for every one of them, which is why v1's `search` can answer
//! the same contact twice (`expander_probes.py` Q4b: two rows for
//! `contact:ann@example.com`). [`crate::services::contact_index`] reads what v1 reads;
//! collapsing those rows would be a change of behaviour, not a fix.

use laravel::time::Timestamp;

use crate::models::data_graph::{GraphKind, GraphRow, GraphStore, Stored, fold_value};

/// v1 `ContactRow.KIND` (`contact.py:24`): the value of the `kind` column, and the only
/// kind this lane reads.
pub const KIND: &str = "contact";

/// v1 `class ContactRow(DataGraphRow)` (`contact.py:23`) as the ClassVars it declared —
/// `KIND` at `:24` and, inherited untouched from the shell, `__search__` at
/// `data_graph.py:53`. `ContactRow` overrides neither `__search__` nor
/// `_REINFORCE_BOOST` (`:55`), so the trait's defaults are v1's values.
///
/// `ContactKind` is v1's `ContactRow` class object — see the naming section in this
/// file's header. It carries no fields because the class carries no state: the state is
/// the rows, and those live behind [`GraphStore`].
pub struct ContactKind;

impl GraphKind for ContactKind {
    fn kind(&self) -> &'static str {
        KIND
    }
}

/// v1 `ContactRow.active_by_key` (`contact.py:26-31`) — "``active = 1`` only,
/// deliberately NOT ``deleted_at``-filtered" is v1's own docstring at `:28-29`, and
/// [`the_soft_deleted_row_is_still_the_one_store_finds`] keeps that literal.
pub fn active_by_key(graph: &GraphStore, key: &str) -> Result<Option<GraphRow>, String> {
    graph.active_by_key(key)
}

/// v1 `ContactRow.store` (`contact.py:33-54`): the exact-key upsert, three branches,
/// none of which supersede.
///
/// `now` is v1's `utc_now().isoformat()` at `:42`, taken ONCE and used for both
/// `first_seen_at` and `last_confirmed_at` on an insert (`:47`, `:53`) — so a fresh row's
/// two stamps are always equal, and only [`GraphStore::reinforce`] ever splits them
/// (`data_graph.py:143-144`). The clock arrives as an argument because v1's is a
/// module-level import a test cannot pin; the caller reads it from
/// [`crate::services::locale`], which is ruling D17's only clock.
///
/// Nothing normalises the key or the value on the way in. v1's gateway is a bare
/// pass-through (`contact_service.py:24-27` — it does not even strip) and the only
/// folding anywhere on this path is the comparison at `contact.py:49`, which is why
/// `index_person` lowercases in its own key build (`contact_resolver.py:42`) while
/// `index_contact_profile` deliberately does not (`:61` — a vCard `fn` keeps its case).
/// Case-folded equality decides *reinforce versus insert*; it never decides what is
/// written.
pub fn store(
    graph: &GraphStore,
    key: &str,
    value: Option<&str>,
    source: Option<&str>,
    now: Timestamp,
) -> Result<Stored, String> {
    // contact.py:43 — the lookup, oldest-active-row semantics included.
    match active_by_key(graph, key)? {
        // contact.py:44-48 — no active row at all.
        None => graph
            .insert(key, value, source, now)
            .map(|id| Stored::Inserted { id }),
        Some(row) if fold_value(value) == row.folded_value() => {
            // contact.py:49-50 — the same value once folded and trimmed. Neither
            // `value` nor `source` is rewritten: `Model.save()`'s UPDATE writes back the
            // fields of the instance (`model.py:113-118`) and `reinforce`
            // (`data_graph.py:136-144`) touches evidence, strength, weight and the two
            // stamps only. Measured at P6e: after storing `"  ZED  "` with source
            // `carddav` over a row holding `Zed` from `imap`, the row still reads
            // `Zed`/`imap`.
            let id = row.id;
            let mut reinforced = row;
            graph.reinforce(&mut reinforced, now)?;
            Ok(Stored::Reinforced {
                id,
                evidence_count: reinforced.evidence_count,
            })
        }
        // contact.py:51-54 — a contradicting value. v1's comment at `:39-41` is explicit
        // that this is a FRESH row: no demote, no supersede, no `valid_from`.
        Some(_) => graph
            .insert(key, value, source, now)
            .map(|id| Stored::Inserted { id }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::data_graph::{
        GraphDraft, GraphRows, SearchConfig, fixture::MemoryGraphRows,
    };
    use std::sync::Arc;

    fn moment(offset_seconds: i64) -> Timestamp {
        Timestamp::constant(1_765_000_000 + offset_seconds, 0)
    }

    fn graph() -> (GraphStore, Arc<MemoryGraphRows>) {
        let rows = Arc::new(MemoryGraphRows::default());
        let store = GraphStore::new(
            Arc::clone(&rows) as Arc<dyn GraphRows>,
            Arc::new(ContactKind),
        );
        (store, rows)
    }

    /// An insert outcome as its rowid, without a panic path, so a wrong branch reads as
    /// a diff rather than a crash.
    fn inserted(stored: Stored) -> Option<i64> {
        match stored {
            Stored::Inserted { id } => Some(id),
            Stored::Reinforced { .. } => None,
        }
    }

    /// A reinforce outcome as `(id, evidence_count)`.
    fn reinforced(stored: Stored) -> Option<(i64, i64)> {
        match stored {
            Stored::Reinforced { id, evidence_count } => Some((id, evidence_count)),
            Stored::Inserted { .. } => None,
        }
    }

    #[test]
    fn a_first_sighting_inserts_and_posts_in_v1s_statement_order() {
        let (graph, rows) = graph();
        let stored = store(
            &graph,
            "contact:ann@example.com",
            Some("Ann Grech"),
            Some("imap"),
            moment(0),
        )
        .expect("first store succeeds");
        assert_eq!(inserted(stored), Some(1), "a first sighting must insert");
        // v1: `Model.save()`'s INSERT (`model.py:105-112`) → `_sync_search_index`'s
        // hand-off (`data_graph.py:66-68`, `:70-78`) → the worker's stamp then posting
        // (`search_expander_service.py:161-164`, `:170-177`). One lookup, in that order.
        assert_eq!(rows.trace(), ["active_by_key", "insert", "stamp", "post"]);
        let stored_row = rows.rows().first().expect("one row").clone();
        assert_eq!(stored_row.kind, KIND);
        assert_eq!(stored_row.key, "contact:ann@example.com");
        assert_eq!(stored_row.value.as_deref(), Some("Ann Grech"));
        assert_eq!(stored_row.source.as_deref(), Some("imap"));
        assert_eq!(stored_row.evidence_count, 1);
        assert_eq!(
            stored_row.storage_strength, 0.5,
            "the DDL default, not a zero"
        );
        assert_eq!(stored_row.retrieval_weight, 1.0);
        assert!(stored_row.active);
        // contact.py:47 — the same `now` in both stamps, and `last_accessed_at` left out
        // of the insert so the DDL's NULL stands until the first reinforce.
        assert_eq!(stored_row.first_seen_at, moment(0));
        assert_eq!(stored_row.last_confirmed_at, moment(0));
        assert_eq!(stored_row.last_accessed_at, None);
        // v1 names six columns and lets the rest default — measured at P6b, where the
        // returned object carries first_seen_at, id, key, kind, last_confirmed_at, source
        // and value and nothing else. The temporal columns stay NULL forever here.
        assert_eq!(stored_row.deleted_at, None);
    }

    #[test]
    fn the_same_value_reinforces_and_writes_nothing_to_the_index() {
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("imap"),
            moment(0),
        )
        .expect("first store");
        let stored = store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("carddav"),
            moment(10),
        )
        .expect("second store");
        assert_eq!(
            reinforced(stored),
            Some((1, 2)),
            "a repeat store of one value must not add a row"
        );
        // data_graph.py:66-68 — `_sync_search_index` is reached only `if is_insert`, and
        // this was an UPDATE. Measured: the spied `enqueue` answered `[]` for a
        // same-value store (`expander_probes.py` Q8) and the row count moved only for the
        // first store (P6c, delta 1).
        let trace = rows.trace();
        assert_eq!(trace.iter().filter(|call| **call == "insert").count(), 1);
        assert_eq!(trace.iter().filter(|call| **call == "post").count(), 1);
        assert_eq!(trace.iter().filter(|call| **call == "stamp").count(), 1);
        assert_eq!(trace.iter().filter(|call| **call == "confirm").count(), 1);
        assert_eq!(rows.rows().len(), 1);
        assert_eq!(rows.postings().len(), 1, "a reinforce re-posts nothing");
        let row = rows.rows().first().expect("one row").clone();
        // data_graph.py:138-144 in v1's order: count first, then the divisor built from
        // the INCREMENTED count. `0.5 + 0.05 / log2(3)` is the literal the shipped
        // interpreter printed at P6d.
        assert_eq!(row.storage_strength, 0.5315464876785729);
        assert_eq!(row.retrieval_weight, 1.0, "reset, not raised (:142)");
        assert_eq!(
            row.first_seen_at,
            moment(0),
            "first_seen_at never moves (:136-144)"
        );
        assert_eq!(row.last_confirmed_at, moment(10));
        assert_eq!(row.last_accessed_at, Some(moment(10)));
        // P6e: reinforce leaves the stored text and the provenance exactly as they were.
        assert_eq!(row.value.as_deref(), Some("Zed"));
        assert_eq!(
            row.source.as_deref(),
            Some("imap"),
            "source is not rewritten"
        );
    }

    #[test]
    fn a_fold_equal_value_reinforces_instead_of_adding_a_second_spelling() {
        // contact.py:49 — `(value or "").lower().strip() == (existing.value or
        // "").lower().strip()`. Measured at P6e: storing `"  ZED  "` over a row holding
        // `"Zed"` bumped evidence to 3 and added no row.
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("imap"),
            moment(0),
        )
        .expect("one");
        store(
            &graph,
            "contact:zed@x.example",
            Some("ZED"),
            Some("imap"),
            moment(1),
        )
        .expect("two");
        store(
            &graph,
            "contact:zed@x.example",
            Some("  ZED  "),
            Some("carddav"),
            moment(2),
        )
        .expect("three");
        assert_eq!(rows.rows().len(), 1);
        let all = rows.rows();
        let only = all.first().expect("one row");
        assert_eq!(only.evidence_count, 3);
        // The stored text is still the FIRST one: the fold is a test, never a write.
        assert_eq!(only.value.as_deref(), Some("Zed"));
    }

    #[test]
    fn a_contradicting_value_inserts_a_fresh_row_and_leaves_the_old_one_active() {
        // contact.py:39-41, measured at P6f: `[(4, 'Zed', 3, 1), (5, 'Zed Morris', 1, 1)]`
        // — both rows active, the new one at evidence 1, nothing demoted.
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("imap"),
            moment(0),
        )
        .expect("first");
        let stored = store(
            &graph,
            "contact:zed@x.example",
            Some("Zed Morris"),
            Some("imap"),
            moment(1),
        )
        .expect("second");
        assert_eq!(inserted(stored), Some(2));
        let all = rows.rows();
        assert_eq!(all.len(), 2);
        assert!(
            all.iter().all(|row| row.active),
            "v1 demotes nothing (:8-11)"
        );
        assert!(all.iter().all(|row| row.deleted_at.is_none()));
        assert_eq!(
            all[0].evidence_count, 1,
            "the old row is not even reinforced"
        );
        assert_eq!(all[1].value.as_deref(), Some("Zed Morris"));
        assert_eq!(all[1].evidence_count, 1);
        // Two postings, because every insert is stamped and posted: v1's index keeps both
        // spellings, which is how one contact ends up twice in a search page
        // (`expander_probes.py` Q4b).
        assert_eq!(rows.postings().len(), 2);
    }

    #[test]
    fn a_key_with_two_active_rows_keeps_answering_the_oldest_one() {
        // The flip-flop, ported rather than fixed. P6h then P6i, verbatim:
        //   P6h rows [(4,'Zed',4),(5,'Zed Morris',1)] | reinforced id: 4
        //   P6i rows [(4,'Zed',4),(5,'Zed Morris',1),(6,'Zed Morris',1)] | returned id: 6
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("imap"),
            moment(0),
        )
        .expect("1");
        store(
            &graph,
            "contact:zed@x.example",
            Some("Zed Morris"),
            Some("imap"),
            moment(1),
        )
        .expect("2");
        let back = store(
            &graph,
            "contact:zed@x.example",
            Some("Zed"),
            Some("imap"),
            moment(2),
        )
        .expect("3");
        assert_eq!(
            reinforced(back),
            Some((1, 2)),
            "P6h reinforced the oldest row"
        );
        let flip = store(
            &graph,
            "contact:zed@x.example",
            Some("Zed Morris"),
            Some("imap"),
            moment(3),
        )
        .expect("4");
        assert_eq!(
            inserted(flip),
            Some(3),
            "P6i: a third row, though row 2 already holds this value"
        );
        let all = rows.rows();
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[1].evidence_count, 1,
            "the second row was never consulted again"
        );
        assert_eq!(all[2].value.as_deref(), all[1].value.as_deref());
    }

    #[test]
    fn the_soft_deleted_row_is_still_the_one_store_finds() {
        // contact.py:28-31 — the lookup filters `active = 1` and NOTHING else, so a
        // soft-deleted row is still the row that gets reinforced. That asymmetry with
        // `live` (which does test `deleted_at IS NULL`, data_graph.py:95) is v1's, and it
        // is read off v1's statement text captured at P1b: its WHERE clause has `kind`,
        // `key` and `active`, and no fourth term.
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(0),
        )
        .expect("first");
        rows.set_deleted(1, Some(moment(5)));
        let again = store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(6),
        )
        .expect("second");
        assert_eq!(
            reinforced(again),
            Some((1, 2)),
            "a deleted_at stamp does not hide a row from the store lookup"
        );
        assert_eq!(rows.rows().len(), 1);
        // ... while the scan leg, which v1 uses for a blank contact list, does hide it.
        assert_eq!(graph.live(None, 10).expect("live").len(), 0);
    }

    #[test]
    fn a_retired_row_makes_the_next_sighting_insert_a_fresh_one() {
        // The other half of the same predicate: `active = 0` DOES hide the row
        // (contact.py:30), so the next sighting starts a new row instead of reviving it.
        // Nothing in this lane ever sets that column — the writer is v1's own migration
        // (`migrations/migration_015_purge_document_data_graph_rows.py`) — so this pins
        // the shape of the predicate rather than a reachable production sequence.
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(0),
        )
        .expect("first");
        rows.set_active(1, false);
        let again = store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(1),
        )
        .expect("second");
        assert_eq!(
            inserted(again),
            Some(2),
            "the invisible row cannot be reinforced"
        );
        assert_eq!(rows.rows().len(), 2);
        assert_eq!(
            rows.rows()[0].evidence_count,
            1,
            "the retired row keeps its count"
        );
    }

    #[test]
    fn nothing_is_trimmed_or_lowered_on_the_way_in() {
        // contact_service.py:24-27 is a bare pass-through — it does not even strip — so
        // the key the caller built is the key that lands in the column, and the folding
        // lives only in the equality test at contact.py:49.
        let (graph, rows) = graph();
        store(
            &graph,
            "  Contact:Ann  ",
            Some("  Ann  "),
            Some("imap"),
            moment(0),
        )
        .expect("store");
        let all = rows.rows();
        let row = all.first().expect("one row");
        assert_eq!(row.key, "  Contact:Ann  ");
        assert_eq!(row.value.as_deref(), Some("  Ann  "));
        // The fold test still fires on the untrimmed, differently-cased pair.
        let again = store(
            &graph,
            "  Contact:Ann  ",
            Some("ann"),
            Some("imap"),
            moment(1),
        )
        .expect("again");
        assert_eq!(reinforced(again), Some((1, 2)));
        assert_eq!(rows.rows().len(), 1);
        assert_eq!(
            rows.rows().first().expect("one row").value.as_deref(),
            Some("  Ann  "),
            "the stored text is never replaced by the folded one"
        );
    }

    #[test]
    fn a_null_value_is_a_real_value_and_folds_to_empty() {
        // `value` is nullable (`data_graph.py:36`; DDL `value TEXT`), and v1's fold turns
        // None into "" before comparing (`contact.py:49`). Measured in
        // `contact_index_probes.py` on the shipped interpreter: two stores of None
        // reinforce, and a store of "" folds equal to them.
        let (graph, rows) = graph();
        store(
            &graph,
            "contact:empty@x.example",
            None,
            Some("imap"),
            moment(0),
        )
        .expect("first");
        let second = store(
            &graph,
            "contact:empty@x.example",
            None,
            Some("imap"),
            moment(1),
        )
        .expect("second");
        assert_eq!(reinforced(second), Some((1, 2)));
        let blank = store(
            &graph,
            "contact:empty@x.example",
            Some(""),
            Some("imap"),
            moment(2),
        )
        .expect("third");
        assert_eq!(reinforced(blank), Some((1, 3)));
        assert_eq!(rows.rows().len(), 1);
        assert_eq!(rows.rows().first().expect("one row").value, None);
        // The posting for a NULL value carries empty text rather than NULL and keeps key
        // and kind: `search_expander_service.py:172` is `fts_vals.get(col) or ''`, and
        // `expander_probes.py` Q7a/Q7b shows the row still matching on the key leg.
        let posting = rows.postings().first().expect("one posting").clone();
        assert_eq!(
            posting.values,
            [
                "contact:empty@x.example".to_string(),
                String::new(),
                KIND.to_string()
            ]
        );
    }

    #[test]
    fn the_contact_kind_is_registered_the_way_v1s_subclass_hook_does_it() {
        // data_graph.py:57-61 → search_config.py:33-38. `GraphStore::new` performs the
        // registration, and the config it registers is the shell's, because
        // `ContactRow` overrides neither `__search__` (data_graph.py:53) nor
        // `_REINFORCE_BOOST` (`:55`). Kinds this lane did not register are not searchable
        // — the guard at `search_expander_service.py:138-143` that left the live 1.4.5
        // database's `user_specific` rows unposted.
        let (graph, _rows) = graph();
        assert_eq!(graph.kind(), KIND);
        assert!(graph.registry().is_searchable(KIND));
        assert_eq!(
            graph
                .registry()
                .config_for(KIND)
                .map(|config| config.fts_table),
            Some("data_graph_fts")
        );
        assert!(!graph.registry().is_searchable("machine_state"));
        assert!(!graph.registry().is_searchable("user_specific"));
        assert!(graph.postable().is_some());
    }

    #[test]
    fn a_kind_that_opted_out_of_search_writes_the_base_row_only() {
        // The `__search__ = None` override is a real declaration
        // (`models/machine_state.py:25`), and `store` must still write the row — v1's
        // guard sits in `_sync_search_index` (`data_graph.py:71-72`), after the save.
        struct Unsearchable;
        impl GraphKind for Unsearchable {
            fn kind(&self) -> &'static str {
                "machine_state"
            }

            fn search_config(&self) -> Option<&'static crate::models::data_graph::SearchConfig> {
                None
            }
        }
        let rows = Arc::new(MemoryGraphRows::default());
        let graph = GraphStore::new(
            Arc::clone(&rows) as Arc<dyn GraphRows>,
            Arc::new(Unsearchable),
        );
        let stored = store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(0),
        )
        .expect("store");
        assert_eq!(inserted(stored), Some(1), "the row is still written");
        assert_eq!(
            rows.trace(),
            ["active_by_key", "insert"],
            "no stamp and no posting, exactly as `:71-72` returns early"
        );
        assert!(rows.postings().is_empty());
        assert!(!graph.registry().is_searchable("machine_state"));
    }

    #[test]
    fn a_bridge_failure_travels_up_as_an_error_rather_than_a_half_write() {
        // v1 lets a save raise (`model.py:105-112` has no handler) and its callers
        // swallow at debug (`contact_resolver.py:46-47`, `:65-66`). The seam here is a
        // `Result`, so the swallowing belongs to the caller and `store` must report the
        // first failure it sees without posting anything behind it.
        struct Broken;
        impl GraphRows for Broken {
            fn active_by_key(&self, _kind: &str, _key: &str) -> Result<Option<GraphRow>, String> {
                Ok(None)
            }

            fn live(&self, _kind: &str, _limit: usize) -> Result<Vec<GraphRow>, String> {
                Ok(Vec::new())
            }

            fn fts(
                &self,
                _kind: &str,
                _terms: &str,
                _limit: usize,
            ) -> Result<Vec<GraphRow>, String> {
                Ok(Vec::new())
            }

            fn insert(&self, _draft: &GraphDraft) -> Result<i64, String> {
                Err("no such table: data_graph".to_string())
            }

            fn confirm(&self, _row: &GraphRow) -> Result<(), String> {
                Ok(())
            }

            fn stamp(&self, _rowid: i64, _at: Timestamp) -> Result<(), String> {
                Ok(())
            }

            fn post(
                &self,
                _rowid: i64,
                _config: &SearchConfig,
                _values: &[String],
            ) -> Result<(), String> {
                Ok(())
            }

            fn unpost(
                &self,
                _rowid: i64,
                _config: &SearchConfig,
                _values: &[String],
            ) -> Result<(), String> {
                Ok(())
            }
        }
        let graph = GraphStore::new(
            Arc::new(Broken) as Arc<dyn GraphRows>,
            Arc::new(ContactKind),
        );
        let outcome = store(
            &graph,
            "contact:ann@example.com",
            Some("Ann"),
            Some("imap"),
            moment(0),
        );
        assert_eq!(outcome.err().as_deref(), Some("no such table: data_graph"));
    }
}
