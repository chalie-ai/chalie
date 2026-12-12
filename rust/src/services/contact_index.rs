//! The production people index — v1 `services/contact_service.py` (27 lines) over
//! v1 `models/contact.py` (54) on v1 `models/data_graph.py` (144).
//!
//! This is the struct the mail lane holds as `Arc<dyn ContactIndex>`
//! (`capabilities/mail/capability.rs:365`, `capabilities/mail/carddav.rs:404`, both
//! constructed through `CarddavContacts::new` at `carddav.rs:412`). Until it existed the
//! only implementors of that seam were test fakes — `grep -rn "impl ContactIndex" src`
//! answered nothing outside a `#[cfg(test)]` block — so an inbound email's sender was
//! parsed, offered to the index, and dropped on the floor.
//!
//! v1 files, cited by line and read from the absolute shipped path
//! `/Users/dylangrech/.chalie/app/backend/…` (version 1.4.5, the app the user runs;
//! `/Users/dylangrech/dev/chalie-v1tip/backend/…` is 1.4.3 and the git-tracked
//! `/Users/dylangrech/dev/chalie-rust/backend/…` is 1.4.1 — all four files of this lane
//! are md5-identical between 1.4.5 and 1.4.3, and 1.4.1 differs, so nothing here was
//! read through a relative path, which is what finds 1.4.1 first inside a worktree).
//!
//! # What v1's gateway actually is
//!
//! `ContactService` is a pass-through: `store(self, key, value, source=None)` returns
//! `ContactRow.store(key, value, source=source)` (`contact_service.py:24-27`) and nothing
//! else — no trimming, no lowercasing, no status envelope (`:2-3`, "contacts render no
//! status envelope (callers ignore the return)"). Its `__init__(mp=None)` keeps a
//! `MessageProcessor` it never reads (`:21-22`), which is why no field of it is ported:
//! the seam has no message processor and the lane needs no clock from it
//! (`:4-6`, "mp-optional (T2) … contacts carry no decay, so no method needs `mp`").
//!
//! Everything of substance is therefore in the model, and it is in
//! [`crate::models::contact`]: the three-branch upsert, the oldest-active-row lookup
//! that makes a flip-flopping name grow a new row per flip, and the non-superseding rule.
//! This file's job is the two seams' shapes: the trait's `Result<(), String>` over v1's
//! discarded row, and the blank-query leg the mail lane routes here.
//!
//! # Oracle
//!
//! Everything below marked "measured" was measured on the shipped interpreter,
//! `/Users/dylangrech/.chalie/venv/bin/python` — python 3.11.14 (Clang 17.0.0),
//! caldav 3.7.0, icalendar 7.3.0, vobject 0.9.9, imapclient 4.1.0, requests 2.34.2,
//! PyYAML 6.0.3, and that interpreter's own sqlite 3.53.3 — never a scratch venv, and
//! never v1's dependency floors (v1 only floors them, so what is installed is the parity
//! contract). Scripts and transcripts live outside the repo, in
//! `/private/tmp/contactidx-probes/`: `contact_index_probes.py` (P-series: the three
//! `store()` branches, the blank and punctuation queries, `live()` vs `search()`),
//! `expander_probes.py` (Q-series: `enqueue` spying, the re-post guard, the unposted-row
//! asymmetry), `fts_delete_values2.py` and `fts_external_scan.py` (A-series: what the
//! `'delete'` command does and does not touch on an external-content table, and that a
//! plain `SELECT` on one proves nothing). `models/data_graph.rs` names the same
//! interpreter in its own header.
//!
//! # Naming: `contact::ContactKind`, not `contact::ContactRow`
//!
//! v1's class is `ContactRow` (`models/contact.py:23`) and the frozen seam's read type is
//! also `ContactRow` (`capabilities/contact_resolver.rs:19`), which is the two-field
//! `key`/`value` pair `search` hands back (`:20-22`, and `contact_resolver.py:94-95`
//! parses `r.key` with `r.value or ""`), not a name/email struct — the resolver parses the
//! display name out of the key itself. One crate, two meanings, and they meet in this file,
//! which imports the DTO and constructs the kind. So the model type is
//! [`crate::models::contact::ContactKind`] — a kind descriptor holding v1's ClassVars, not
//! a row — and every `ContactRow` string left in these comments is a citation of v1's
//! Python class, never a Rust path. Measured: `grep -rn 'struct ContactRow' rust/src`
//! answers one hit, in `contact_resolver.rs`.
//!
//! # Divergences, named
//!
//! * **D-CI-1 — a blank query is v1's `key ASC` scan, not v1's `search`.** The frozen
//!   trait (`capabilities/contact_resolver.rs:28-32`) has one read method, and
//!   `capabilities/mail/carddav.rs:588-600` calls it twice for two different v1 paths:
//!   with a query for the FTS leg, and with `""` for the leg that v1 spells
//!   `ContactRow.live().order_by("key ASC").limit(n)` (`carddav_handler.py:201-205`,
//!   `abilities/contacts.py:105-108`). That file's own D7 says the index implementation
//!   must render the empty query as the scan and never as a match, because a raw
//!   `MATCH ''` is a syntax error — measured on the shipped interpreter as
//!   `sqlite3.OperationalError: fts5: syntax error near ""`
//!   (`contact_index_probes.py` P3d). So: whitespace-only means the scan. A query that is
//!   non-blank but yields no FTS terms (`"!!!"`, anything with no word characters) is
//!   NOT routed to the scan, because v1 does not route it either: `data_graph.py:102-103`
//!   returns `[]` before the SQL, and P2 shows exactly that for `'!!!'`.
//! * **D-CI-2 — the posting happens in the open, because v2 has no worker.** v1's
//!   `save()` only hands the rowid to a queue (`data_graph.py:66-68` → `:70-78`) and
//!   `SearchExpanderService._mark_indexed` writes the stamp and the posting later, in its
//!   own transaction (`search_expander_service.py:145-146`, `:161-177`). Measured, twice:
//!   `contact_index_probes.py` P7c shows `indexed_at` NULL on all three rows a flip-flop
//!   created, and `expander_probes.py` Q2a shows `search('ann')` answering `[]` for a row
//!   that is present in `data_graph` until `_process` runs. Here [`GraphStore::insert`]
//!   asks for the INSERT and its posting as ONE [`GraphRows::save_posted`] call, so a
//!   contact is searchable the moment it is stored. Both multi-statement units —
//!   `save_posted` (insert, stamp, post) and [`GraphRows::repost`] (stamp, optional
//!   `'delete'`, post) — exist precisely so v1's transaction has somewhere to live: each
//!   default is those statements in v1's order, and the bridge overrides the ONE method to
//!   run them on a single connection inside a single transaction. They are METHODS rather
//!   than two calls each because a sync seam hopped across a runtime boundary cannot hold a
//!   pooled connection between round trips, and v1's `save()`-then-post is two round trips
//!   unless something binds them. Both overrides are proven reachable through
//!   `Arc<dyn GraphRows>` in `models/data_graph.rs`
//!   (`the_insert_and_its_posting_are_one_call_the_bridge_can_override`,
//!   `the_repost_unit_is_v1s_order_and_overridable_through_the_trait_object`). Until the
//!   bridge overrides them, the trio is atomic in v1 and not here — the only place in this
//!   lane where that is true, and
//!   one method's work in the registration wave, not a schema question. That is strictly
//!   more timely and never less correct: the guard the worker
//!   applied to a kind before posting (`:138-143`) is applied by
//!   [`GraphStore::postable`], on the same registry fact.
//! * **D-CI-3 — deliberate divergence: one stamp form, where v1's column holds two.**
//!   v1 writes `indexed_at` from SQL's clock (`search_expander_service.py:162`
//!   `datetime('now')`), which reads `2026-12-11 22:18:45` — space-separated, second
//!   precision — while every other timestamp in the row is Python's
//!   `utc_now().isoformat()` and reads `2026-12-11T22:16:25.762659+00:00` (both shapes
//!   measured, P8a and Q3b). v2 binds the caller's timestamp instead, through
//!   [`crate::models::data_graph::MARK_INDEXED_SQL`], because the mixed column is a sort
//!   hazard rather than a cosmetic one: the string-ordered reads over this table treat
//!   `' '` (0x20) as less than `'T'` (0x54), which is the trap
//!   `agent/review_window.rs:223` records. Rows a 1.4.x app left behind still hold both
//!   shapes, and they read back through `services::locale::parse_utc_opt`
//!   (`locale.rs:476-490`), which normalises the space to a `T` before parsing. Both
//!   forms are UTC, which is all ruling D17 asks of stored time, and nothing from this
//!   column is ever rendered to a user.
//! * **Not a divergence — the read-modify-write window is v1's own.** This upsert is a
//!   lookup and then a write with nothing wrapped around it, and it was filed here as a
//!   gap until it was measured. On 1.4.5 `models/data_graph.py` runs to **144 lines and
//!   contains the word `transaction` zero times**, and `models/model.py:100-120` — the
//!   `save()` it delegates to — is one `connection.execute` INSERT or UPDATE with no
//!   wrapper, so **v1's `store()` is a read-modify-write on autocommit exactly like**
//!   **this one**. Nor is there a constraint to honour instead: `schema.sql:388-393`
//!   declares six plain `CREATE INDEX` statements and no UNIQUE on `(key, kind)`, so
//!   `ON CONFLICT(key, kind) DO UPDATE` is an `OperationalError` against v1's own schema
//!   rather than a fix. A lost update therefore grows a second active row here as it does
//!   there, pinned by
//!   `models::data_graph::a_lost_update_leaves_two_active_rows_because_v1_has_nothing_to_refuse`.
//!   What v1 has and this seam cannot is one connection across the worker's three posting
//!   statements (`search_expander_service.py:145-146`); the `GraphStore` header says why
//!   that decision belongs to the bridge rather than to this file.
//! * **D-CI-5 — reads only ever see what v1 sees.** Both legs filter
//!   `active = 1 AND deleted_at IS NULL` (`data_graph.py:95`, `:109`) and the FTS leg is
//!   rank-ordered (`:110`), so duplicates from the flip-flop are ranked by SQLite rather
//!   than collapsed here. v1 never deletes a contact row — the only `DELETE FROM
//!   data_graph` statements in the shipped tree are a migration
//!   (`migrations/migration_015_purge_document_data_graph_rows.py:43`) and a
//!   `user_specific` cleanup in `run.py:177`, neither of them the contact lane — which is
//!   why the frozen trait has no remove method and this file misses nothing.

use std::sync::Arc;

// PATCH REQUEST (one line, in a file this lane does not own — `capabilities/mod.rs:31-34`).
// `ContactRow` must be named by this file because the frozen `ContactIndex::search`
// returns `Vec<ContactRow>` (`contact_resolver.rs:31`), and Rust's rule is that a private
// module is visible to its own descendants only: `mod contact_resolver` is private to
// `capabilities` (`capabilities/mod.rs:19`), which is exactly why
// `capabilities/mail/carddav.rs:646` may write
// `use crate::capabilities::contact_resolver::ContactRow`; a file under `services/` may
// not. The re-export list carries every other name the
// seam needs and is missing this one. Applied form, verbatim:
//
// ```text
// pub use contact_resolver::{
//     CONTACT_KEY_PREFIX, ContactIndex, ContactRow, index_contact_profile, index_person,
//     parse_contact_row, resolve as resolve_contact,
// };
// ```
//
// Patch file: `deltas/inc-e-capabilities-mod.patch` (13 lines, one hunk, 2 - / 2 +).
// Without it the crate cannot compile this file, so if you would rather not widen that
// list, the alternative is `pub mod contact_resolver;` in `capabilities/mod.rs` — which
// your ruling 11 forbids, because it silences the dead-code lint across that module.
use crate::capabilities::{ContactIndex, ContactRow};
use crate::models::contact;
use crate::models::data_graph::{GraphRow, GraphRows, GraphStore, KindRegistry, Stored};
use crate::services::locale;

/// v1 `ContactService` (`contact_service.py:18-27`).
///
/// The type keeps v1's name; the file is named for the seam it implements, because
/// `ContactIndex` is what the mail lane holds and the index is what v2 has to call.
/// v1's constructor argument (`mp`, `:21-22`) is not ported — the class never reads it,
/// and the seam has no message processor to hand it.
pub struct ContactService {
    graph: GraphStore,
}

impl ContactService {
    /// Bind the contact lane to a storage bridge. The registration
    /// `__init_subclass__` would have performed (`data_graph.py:57-61` →
    /// `search_config.py:33-34`) happens here, once, which is what makes `contact` a
    /// searchable kind in this process at all.
    pub fn new(rows: Arc<dyn GraphRows>) -> Self {
        Self {
            graph: GraphStore::new(rows, Arc::new(contact::ContactKind)),
        }
    }

    /// The same over a registry the caller owns — v1's process-global `_REGISTRY`
    /// (`search_config.py:30`), which is what the expander's kind guard reads
    /// (`search_expander_service.py:138-143`). A kind absent from that registry posts
    /// nothing, and that is the difference between this lane and the `user_specific`
    /// rows the live 1.4.5 database left unindexed.
    pub fn with_registry(rows: Arc<dyn GraphRows>, registry: KindRegistry) -> Self {
        Self {
            graph: GraphStore::with_registry(rows, Arc::new(contact::ContactKind), registry),
        }
    }

    /// The shell this index writes through — so a caller that needs the scan leg, the
    /// reinforce arithmetic or the posting paths directly can reach them without a second
    /// binding to the same bridge.
    pub fn graph(&self) -> &GraphStore {
        &self.graph
    }

    /// v1 `ContactRow.store`'s answer, which every v1 caller throws away
    /// (`contact_service.py:27`, `contact_resolver.py:41-45`). Kept as a method because
    /// the trait's `store` discards it and a test needs to tell insert from reinforce.
    pub fn store_row(
        &self,
        key: &str,
        value: Option<&str>,
        source: Option<&str>,
    ) -> Result<Stored, String> {
        contact::store(&self.graph, key, value, source, locale::utc_now())
    }
}

impl ContactIndex for ContactService {
    /// v1 `ContactService.store` (`contact_service.py:24-27`) →
    /// `ContactRow.store` (`contact.py:33-54`).
    ///
    /// The key arrives already carrying `contact:` — v1 builds it at the call site
    /// (`contact_resolver.py:42` lowercases the address, `:61` keeps a vCard `fn` exactly
    /// as the directory spelled it) and the gateway strips nothing (`:24-27`). Nothing
    /// here trims, folds or validates either: `contact:<empty>` is a row v1 would write.
    ///
    /// The error is returned rather than logged because the caller is v1's own swallow at
    /// `contact_resolver.py:46-47` / `:65-66`, which logs at debug and carries on: an
    /// unindexable sender is not a failure the mail lane can act on, and this seam's
    /// `Result` is the only place that distinction can be made.
    fn store(&self, key: &str, value: &str, source: &str) -> Result<(), String> {
        self.store_row(key, Some(value), Some(source))
            .map(|stored| match stored {
                // v1 returns the row and no caller reads it; the trait has no place for
                // it, so what a caller gets is the boolean it can actually use.
                Stored::Inserted { .. } | Stored::Reinforced { .. } => (),
            })
    }

    /// v1's two contact reads, chosen by the shape of the query — see D-CI-1.
    ///
    /// Non-blank: `ContactRow.search(identifier.strip(), limit)`
    /// (`contact_resolver.py:92` → `data_graph.py:98-117`), ranked by
    /// `data_graph_fts.rank`, with v1's two non-fatal answers (`[]` for no terms at
    /// `:102-103`, `[]` for a failed statement at `:114-118`) preserved inside
    /// [`GraphStore::search`].
    ///
    /// Blank: `ContactRow.live().order_by("key ASC").limit(limit)`
    /// (`carddav_handler.py:204`, `abilities/contacts.py:107`). A bridge error on this
    /// leg is an empty page, because the caller has no error channel either:
    /// `carddav.rs:588` renders `Vec<Value>` into `{"contacts": […], "count": n}` and v1
    /// has no failure text for this tool.
    fn search(&self, query: &str, limit: usize) -> Vec<ContactRow> {
        if query.trim().is_empty() {
            return self
                .graph
                .live(None, limit)
                .unwrap_or_default()
                .into_iter()
                .map(indexed)
                .collect();
        }
        self.graph
            .search(query, limit)
            .into_iter()
            .map(indexed)
            .collect()
    }
}

/// v1's row-to-`ContactRow` step (`contact_resolver.py:94-95` reads `r.key` and
/// `r.value or ""`): the two columns the resolver looks at, with a NULL value folded to
/// empty text exactly as Python's `or ""` does. The rest of the row — the strength, the
/// stamps, the evidence count — decides nothing at that call site, so it is not carried.
fn indexed(row: GraphRow) -> ContactRow {
    ContactRow {
        key: row.key,
        value: row.value.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::data_graph::{DATA_GRAPH_SEARCH, SearchConfig, fixture::MemoryGraphRows};
    use laravel::time::Timestamp;

    #[derive(Default)]
    struct Failing {
        reason: String,
    }

    impl GraphRows for Failing {
        fn active_by_key(&self, _kind: &str, _key: &str) -> Result<Option<GraphRow>, String> {
            Err(self.reason.clone())
        }

        fn live(&self, _kind: &str, _limit: usize) -> Result<Vec<GraphRow>, String> {
            Err(self.reason.clone())
        }

        fn fts(&self, _kind: &str, _terms: &str, _limit: usize) -> Result<Vec<GraphRow>, String> {
            Err(self.reason.clone())
        }

        fn insert(&self, _draft: &crate::models::data_graph::GraphDraft) -> Result<i64, String> {
            Err(self.reason.clone())
        }

        fn confirm(&self, _row: &GraphRow) -> Result<(), String> {
            Err(self.reason.clone())
        }

        fn stamp(&self, _rowid: i64, _at: Timestamp) -> Result<(), String> {
            Err(self.reason.clone())
        }

        fn post(
            &self,
            _rowid: i64,
            _config: &SearchConfig,
            _values: &[String],
        ) -> Result<(), String> {
            Err(self.reason.clone())
        }

        fn unpost(
            &self,
            _rowid: i64,
            _config: &SearchConfig,
            _values: &[String],
        ) -> Result<(), String> {
            Err(self.reason.clone())
        }
    }

    fn index() -> (ContactService, Arc<MemoryGraphRows>) {
        let rows = Arc::new(MemoryGraphRows::default());
        (
            ContactService::new(Arc::clone(&rows) as Arc<dyn GraphRows>),
            rows,
        )
    }

    #[test]
    fn the_seam_is_implemented_for_real_and_holds_the_contact_kind() {
        // The claim this file exists to make: `ContactIndex` has a production
        // implementor, and it indexes into kind 'contact' and nowhere else.
        let (service, rows) = index();
        let holder: Arc<dyn ContactIndex> = Arc::new(service);
        holder
            .store("contact:ann@example.com", "Ann Grech", "imap")
            .expect("store through the seam");
        assert_eq!(rows.rows().first().expect("one row").kind, "contact");
        assert_eq!(
            rows.postings().first().expect("one posting").values[2],
            "contact",
            "the posting carries the kind in v1's third `fts_columns` slot"
        );
    }

    #[test]
    fn a_sighting_then_a_sighting_of_the_same_name_writes_one_row() {
        // The point of the whole lane: contacts accumulate proof instead of rows
        // (`contact.py:49-50`), measured at P6c/P6d.
        let (service, rows) = index();
        service
            .store("contact:ann@example.com", "Ann Grech", "imap")
            .expect("first");
        service
            .store("contact:ann@example.com", "Ann Grech", "carddav")
            .expect("second");
        assert_eq!(rows.rows().len(), 1);
        assert_eq!(rows.rows().first().expect("one row").evidence_count, 2);
        // And only one stamp, only one posting: the second store is an UPDATE
        // (`data_graph.py:66-68`, Q8).
        let trace = rows.trace();
        assert_eq!(trace.iter().filter(|call| **call == "post").count(), 1);
        assert_eq!(trace.iter().filter(|call| **call == "stamp").count(), 1);
    }

    /// The one test in this lane that prevents CORRUPTION rather than a wrong answer.
    ///
    /// `A35`: a second FTS5 `'delete'` command for a rowid with nothing left is
    /// `database disk image is malformed`, measured on the shipped interpreter's SQLite
    /// 3.53.3. It is reachable only through the purge path, and v1's `ContactRow.store`
    /// (`contact.py:33-54`) has no purge in any of its three branches — a flip-flop
    /// INSERTs, it never deletes a posting. So the service must be provably delete-free
    /// across a whole flip-flop, and a purge of what it left behind must be idempotent.
    /// Both claims are read off the recorded call count, never off a return value, so a
    /// polite fake cannot hide a second delete.
    #[test]
    fn a_flip_flop_through_the_service_deletes_no_posting_and_a_purge_deletes_once() {
        let (service, rows) = index();
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("first sighting");
        service
            .store("contact:ann@example.com", "Zed", "carddav")
            .expect("a contradicting name");
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("the revert");
        assert!(
            rows.drops().is_empty(),
            "not one 'delete' across three stores — v1's store() has no purge to port"
        );
        assert_eq!(
            rows.rows().len(),
            2,
            "and the twin row is still v1's, P6h/P6i reproduced rather than fixed"
        );
        let mut all = rows.rows();
        for row in &mut all {
            service
                .graph()
                .purge(row)
                .expect("every row this lane wrote was posted, so each has a posting to drop");
        }
        assert_eq!(rows.drops().len(), 2, "one delete per posting that existed");
        for row in &mut all {
            service
                .graph()
                .purge(row)
                .expect("a second pass is a no-op, not a failure");
        }
        assert_eq!(
            rows.drops().len(),
            2,
            "and it asked for NOTHING — the already-purged rowid is never deleted twice from this layer"
        );
        assert!(
            rows.postings().is_empty(),
            "so the index is left empty rather than malformed"
        );
    }

    #[test]
    fn the_gateway_passes_the_key_through_unaltered() {
        // contact_service.py:24-27 strips and lowercases nothing; the only folding in
        // v1 is the equality test at contact.py:49. So `contact:Ann@Example.COM` and
        // `contact:ann@example.com` are two different keys, which is why
        // `index_contact_profile` keys on the name instead (`contact_resolver.py:61`).
        let (service, rows) = index();
        service
            .store("Contact:Ann@Example.COM", "Ann", "imap")
            .expect("store");
        assert_eq!(
            rows.rows().first().expect("one row").key,
            "Contact:Ann@Example.COM"
        );
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("store");
        assert_eq!(rows.rows().len(), 2, "v1 would write two rows here too");
    }

    #[test]
    fn a_blank_query_is_the_key_scan_and_not_a_match() {
        // D-CI-1, and the whole reason `""` reaches this method at all:
        // carddav.rs:593-599's scan leg. v1's `search('')` answers `[]`
        // (data_graph.py:102-103, measured P2/P3b); v1's list tool answers the scan
        // (`carddav_handler.py:201-205`).
        let (service, rows) = index();
        for (key, value) in [
            ("contact:zed@x.example", "Zed"),
            ("contact:ann@example.com", "Ann"),
            ("contact:moe@example.com", "Moe"),
        ] {
            service.store(key, value, "carddav").expect("store");
        }
        let page = service.search("", 2);
        assert_eq!(
            page.iter()
                .map(|row| row.key.as_str())
                .collect::<Vec<&str>>(),
            vec!["contact:ann@example.com", "contact:moe@example.com"],
            "`key ASC`, and the limit honoured"
        );
        let trace = rows.trace();
        assert_eq!(
            trace.iter().filter(|call| **call == "fts").count(),
            0,
            "no MATCH was ever issued for a blank query"
        );
        assert!(trace.contains(&"live".to_string()));
    }

    #[test]
    fn whitespace_only_is_blank_because_v1_strips_before_asking() {
        // contact_resolver.py:92 passes `identifier.strip()`, and carddav.rs:589 trims
        // before testing for emptiness, so `"   "` can only mean the scan leg.
        let (service, rows) = index();
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("store");
        assert_eq!(service.search("   ", 5).len(), 1);
        assert!(
            !rows.trace().iter().any(|call| call == "fts"),
            "still no FTS statement"
        );
    }

    #[test]
    fn a_punctuation_query_takes_the_match_leg_and_answers_empty_as_v1_does() {
        // The half of D-CI-1 that must NOT become the scan: v1's `search('!!!')` returns
        // `[]` without touching a connection (`data_graph.py:102-103`, measured P2),
        // because the sanitiser leaves it with no terms.
        let (service, rows) = index();
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("store");
        assert!(service.search("!!!", 5).is_empty());
        assert!(
            !rows.trace().iter().any(|call| call == "live"),
            "the scan leg was not reached either"
        );
    }

    #[test]
    fn the_match_leg_ranks_rather_than_orders_by_key() {
        // v1's `ORDER BY data_graph_fts.rank` (`data_graph.py:110`): what comes back is
        // whatever matched, in SQLite's order — never re-sorted here, and never
        // deduplicated despite the flip-flop producing several postings per key.
        let (service, _rows) = index();
        service
            .store("contact:zed@x.example", "Zed Morris", "imap")
            .expect("first");
        service
            .store("contact:zed@x.example", "Zed", "imap")
            .expect("contradicting value: v1 adds a row rather than superseding");
        let found = service.search("zed", 5);
        assert_eq!(found.len(), 2, "both rows match, as they do in v1 (Q4b)");
        assert_eq!(
            found
                .iter()
                .map(|row| row.value.as_str())
                .collect::<Vec<&str>>(),
            vec!["Zed Morris", "Zed"]
        );
    }

    #[test]
    fn an_unposted_row_is_invisible_to_a_query_and_visible_to_the_scan() {
        // The one ordering fact this lane has to honour: `live` reads the base table and
        // `search` reads the index. Measured on the shipped interpreter, in both
        // directions: Q8 (`search('zed')` -> `[]` while the row was in `data_graph`) and
        // `fts_external_scan.py` A22 (a `MATCH` on a table nothing was posted to answers
        // nothing, even though `A20`-`A21` show a plain scan of the same table returning
        // every content row).
        let (service, rows) = index();
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("store");
        rows.forget_posting(1);
        assert!(service.search("ann", 5).is_empty());
        assert_eq!(service.search("", 5).len(), 1);
    }

    #[test]
    fn a_null_valued_row_reads_back_as_empty_text_the_way_v1s_or_empty_does() {
        // `data_graph.value` is nullable (`data_graph.py:36`) and the resolver reads
        // `r.value or ""` (`contact_resolver.py:95`). Nothing in this lane writes a NULL —
        // `index_person` refuses an empty display (`contact_resolver.py:37-39`) — so the
        // row is planted, which is how v1's own `store(k, None)` behaves (measured:
        // `contact_index_probes.py` P6j/P6k, the second None store reinforcing the first).
        let (service, rows) = index();
        service
            .store_row("contact:none@x.example", None, Some("imap"))
            .expect("store a NULL value");
        let page = service.search("", 5);
        assert_eq!(page.first().expect("one row").value, "");
        assert_eq!(rows.rows().first().expect("one row").value, None);
    }

    #[test]
    fn a_broken_bridge_is_an_empty_page_and_a_reported_store() {
        // v1 swallows a failed search at debug and returns `[]`
        // (`data_graph.py:114-118`, `contact_resolver.py:99-101`), and swallows a failed
        // write one level up (`contact_resolver.py:46-47`). So the read leg answers
        // nothing, and the write leg reports rather than deciding for its caller.
        let broken = Arc::new(Failing {
            reason: "no such table: data_graph_fts".to_string(),
        });
        let service = ContactService::new(broken as Arc<dyn GraphRows>);
        assert!(service.search("", 5).is_empty());
        assert!(service.search("ann", 5).is_empty());
        assert_eq!(
            service
                .store("contact:ann@example.com", "Ann", "imap")
                .err()
                .as_deref(),
            Some("no such table: data_graph_fts")
        );
    }

    #[test]
    fn a_kind_absent_from_the_registry_writes_the_row_and_posts_nothing() {
        // D-CI-2's guard: the worker skipped a row whose kind no class registered
        // (`search_expander_service.py:138-143`), which is why the live 1.4.5 database
        // holds `user_specific` rows with `indexed_at` NULL. `with_registry` is the door
        // a caller uses to bring a broader registry than this lane's own one kind.
        let rows = Arc::new(MemoryGraphRows::default());
        let service = ContactService::with_registry(
            Arc::clone(&rows) as Arc<dyn GraphRows>,
            KindRegistry::default(),
        );
        service
            .store("contact:ann@example.com", "Ann", "imap")
            .expect("store");
        assert_eq!(rows.rows().len(), 1, "the base row is still written");
        assert!(rows.postings().is_empty(), "and nothing was posted");
        let trace = rows.trace();
        assert!(
            trace.contains(&"insert".to_string()),
            "the base row is still written: {trace:?}"
        );
        assert!(
            !trace.contains(&"stamp".to_string()) && !trace.contains(&"post".to_string()),
            "an unregistered kind stamps nothing and posts nothing; the active-row read still shows: {trace:?}"
        );
        // The blank scan leg still finds it, which is v1's exact asymmetry: `live` reads
        // the table, `search` reads the index.
        assert_eq!(service.search("", 5).len(), 1);
        assert!(service.search("ann", 5).is_empty());
    }

    #[test]
    fn the_bound_registry_is_the_one_the_shell_registered_for_itself() {
        let (service, _rows) = index();
        assert!(service.graph().registry().is_searchable("contact"));
        assert_eq!(
            service
                .graph()
                .postable()
                .map(|config: &'static SearchConfig| config.fts_table),
            Some(DATA_GRAPH_SEARCH.fts_table)
        );
    }
}
