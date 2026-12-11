//! CardDAV contact source — the port of v1 `mail_capability/carddav_handler.py`
//! (340 lines) onto the two frozen seams of this lane.
//!
//! Mapping, method for method:
//!
//! | v1                                          | here                                |
//! |---------------------------------------------|-------------------------------------|
//! | `CarddavHandler.open_client` (`:53-66`)      | [`CarddavContacts::open`]           |
//! | `CarddavHandler.sync_contacts` (`:70-102`)   | [`CarddavContacts::sync_contacts`]  |
//! | `CarddavHandler._parse_cards` (`:104-117`)   | `parse_cards`                       |
//! | `CarddavHandler.parse_vcard` (`:122-160`)    | `mail/vcard.rs::parse_vcard`        |
//! | `CarddavHandler.index_contacts` (`:164-177`) | `index_contacts`                    |
//! | `CarddavHandler.monitor` (`:179-182`)        | `MailMonitor::sync`                 |
//! | `CarddavHandler.list_contacts` (`:188-215`)  | `ContactSource::list`               |
//! | `CarddavHandler.get_contact` (`:217-227`)    | `ContactSource::get`                |
//! | `_get_address_books` (`:299-320`)            | `address_books` (a documented no-op) |
//! | `_fetch_vcard_objects` (`:322-327`)          | `fetch_book`                        |
//! | `_extract_vcard_data` (`:330-340`)           | `card_data`                         |
//!
//! There is no `get_contact_profiles` in v1; `ContactSource::profiles` is bound to
//! the one `Vec<Map<String, Value>>` producer this file has, `sync_contacts`. P19.
//!
//! # Per-leg transcript, measured against the fake
//!
//! Method and count per leg, which is what a later reader needs before adding a
//! request. `N` is the number of listed objects.
//!
//! | leg | `caldav` 3.7.0 (contract) | `caldav` 3.1.0 (first pass) |
//! |-----|---------------------------|-----------------------------|
//! | `open`  | 1 × `PROPFIND` depth 0 (`current-user-principal`) | same |
//! | `list`  | **0 requests** — index only (P4) | same |
//! | `get`   | **0 requests** — index only (P5) | same |
//! | `sync`  | 1 × `PROPFIND` depth 0, 1 × `REPORT` **depth 0**, N × `GET` | 1 × `PROPFIND` depth 0, 1 × `REPORT` **depth 1**, N × `GET` |
//! | `sync`, server refuses the `REPORT` | v1: + 1 × `REPORT` **depth 1** (`calendar-query`) + 1 × `calendar-multiget`, **0 contacts**; this port: nothing further (P15, D9) | v1: same outcome, no multiget |
//!
//! Address-book discovery costs **zero requests in both versions** because the
//! library has no address-book surface to ask (P13) — not because a configured
//! address-book URL short-circuits it, and not because the principal `PROPFIND`
//! response answered one: the fake would have served an `addressbook-home-set` and
//! was never asked. Adding a discovery `PROPFIND` here would be a permanent extra
//! request per sync for a property neither `caldav` tree can name.
//!
//! # Probes
//!
//! Interpreter and libraries, probed twice because the first pass used the wrong
//! `caldav`:
//!
//! * First pass — `/opt/homebrew/bin/python3.11` → Python 3.11.14, `caldav` **3.1.0**,
//!   `vobject` 0.9.9, `requests` 2.32.5.
//! * Confirmed against, and the contract this file follows — the shipped venv
//!   `/Users/dylangrech/.chalie/venv/bin/python` → Python 3.11.14, `caldav` **3.7.0**,
//!   `vobject` 0.9.9, `requests` 2.34.2, `lxml` 6.1.3, `urllib3` 2.8.0, `icalendar`
//!   7.3.0. v1 only *floors* these (`backend/pyproject.toml:55` `caldav>=1.3.0`), so
//!   the installed versions are the parity contract, not the floor.
//!
//! The version gap is not cosmetic: 3.7.0 posts the sync `REPORT` at `Depth: 0` with
//! the token **before** the sync-level, where 3.1.0 posted `Depth: 1` the other way
//! round (P14), and its fallback `REPORT` asks for three properties where 3.1.0 asked
//! for one (P15). Both were re-measured with the same probe scripts on both trees.
//! No fallback body is built here at all, because P15 shows the retry cannot return a
//! contact on either tree.
//!
//! Wire probes drove the real v1 module against an in-process `http.server` DAV fake
//! (`/private/tmp/cdv-probe/`, `t37.py` for the refused/accepted matrices and
//! `t37b.py`–`t37g.py` for the header set and the fallback legs) that records method,
//! path, `Depth`, `Content-Type`, `Authorization` and the whole request body. Ordering
//! and matching probes used `sqlite3` against v1's `data_graph_fts` definition
//! (`backend/schema.sql`).
//!
//! Which tree produced each probe, so a later reader can tell shipped truth from
//! history. `/private/tmp/cdv-probe/shape.py` is the refusal-body matrix (P15) and
//! `/private/tmp/cdv-live/probe.py` the `synok` / `inline` / `refused` control.
//!
//! | probe | tree | basis |
//! |---|---|---|
//! | P1, P2, P3 | 3.7.0, identical under 3.1.0 | `vobject` is 0.9.9 in both; the parse legs did not move |
//! | P4, P5, P6, P7, P8, P9 | neither — no DAV library in them | `sqlite3` on v1's `data_graph_fts` DDL plus v1 source |
//! | P10, P11, P12, P18, P19 | 3.7.0, identical under 3.1.0 | v1 source and the live fake; shapes unchanged |
//! | **P13, P14, P15, P16, P17, P20** | **both, measured separately** | the version delta *is* the finding; P14 and P15 differ, P13 and P16–P17 and P20 agree |
//!
//! * **P1 — what a contact is.** `parse_vcard` returns nine keys and nothing else,
//!   in this order: `uid`, `fn`, `given_name`, `family_name`, `nickname`, `emails`,
//!   `phones`, `org`, `title` (`:138-159`). A card with neither `fn` nor `emails`
//!   returns `None` (`:136`) and is dropped by `_parse_cards` (`:112-114`). `fn` is
//!   the identity a human sees; the *lookup* key is `fn` too (P5, P9).
//! * **P2 — `N` and `ORG`.** vobject parses `N:Devereux;Ann;;;` into a `Name`
//!   object with `.given`/`.family`, so `_vcard_name` yields `("Ann", "Devereux")`
//!   while `_vcard_text(card, "fn")` returns the whole `FN` verbatim (`:246-258`).
//!   `ORG:Acme;;R&D` comes back as the list `['Acme', '', 'R&D']` and `_vcard_org`
//!   joins the truthy parts with one space → `"Acme R&D"` (`:281-297`, observed
//!   `repr` of `.value`).
//! * **P3 — phone and email types are kept, never filtered.** `_vcard_typed_list`
//!   emits `{"value": str(obj.value).strip(), "type": t}` where `t` is **only the
//!   first `TYPE` parameter, lowercased**, and `"other"` when there is none
//!   (`:260-279`). Observed: `TEL;TYPE=CELL,VOICE,PREF` → `{"value":
//!   "+356 7987 1122", "type": "cell"}`; `EMAIL;TYPE=WORK` → `"work"`; a bare
//!   `EMAIL` → `"other"`; `TYPE=X-UNKNOWN` → `"x-unknown"`. **v1 has no `pref`
//!   handling at all** — `PREF` is just another token and it is lost because it is
//!   not first. `mail/vcard.rs` already ports this rule (`TYPE_OTHER`), so this
//!   file only calls `parse_vcard`.
//! * **P4 — `list` never touches the server.** `list_contacts` (`:188-215`) has
//!   exactly two legs: a non-blank `query` goes to
//!   `contact_resolver.resolve(query, limit=limit)`; a blank or absent query reads
//!   `ContactRow.live().order_by("key ASC").limit(limit).get()` and maps each row
//!   through `_parse_contact_row`. Both return `{"contacts": [...], "count": len}`.
//!   The `try` around the scan leg swallows its exception into `contacts = []`
//!   (`:211-213`), so a broken index renders as an empty list, not as an error. Not
//!   one CardDAV request happens on either leg.
//! * **P5 — what `identifier` matches against.** `get_contact` (`:217-227`) is
//!   three lines: trim; empty → `{"error": "identifier is required"}`;
//!   `resolve(identifier, limit=1)`, nothing → `{"error": "Contact not found"}`;
//!   else `{"contact": matches[0]}`. `resolve` (`contact_resolver.py:56-77`,
//!   mirrored by `contact_resolver.rs`) searches the FTS index over the `data_graph`
//!   rows, so an identifier matches a **row key** — for a CardDAV profile
//!   `contact:{fn}` (P9) — or the indexed value text. `uid`, `tel` and `email`
//!   answer only because they sit inside the JSON value the porter `unicode61`
//!   tokenizer broke into words. There is no UID-then-name-then-phone order and no
//!   server-side retry: live probe `resolve("ann")` returned `contact:Ann Devereux`
//!   because its value carries `ann@acme.example`, and with an empty stub index
//!   `get_contact({"identifier": "Ann"})` answered `{"error": "Contact not found"}`
//!   with zero DAV traffic.
//! * **P6 — the query is a fold and a token prefix, not a substring.**
//!   `models/data_graph.py` builds `MATCH` as `" ".join(f"{token}*" ...)` over
//!   `\w+` tokens against `fts5(key, value, kind, tokenize='porter unicode61')`.
//!   Observed: `'ann'` matches `Ann`, `Annabel` and `ann@…`; `'dev'` does **not**
//!   match `Devereux`; `'mile'` does not either; accents fold (`Émile` answers
//!   `emil`). A blank query is an FTS5 syntax error, which is why v1 uses the table
//!   scan for it. All of that is behind [`ContactIndex::search`] in the other lane;
//!   this file only picks the leg and passes the query trimmed.
//! * **P7 — sort order.** Query leg: FTS `rank`, ties by rowid ascending (observed
//!   `('contact:Ann Devereux', 1)` ahead of `('contact:Annabel Ash', 6)` for
//!   `'ann'`). Scan leg: `key ASC` byte order, observed `['contact:Ann Devereux',
//!   'contact:Annabel Ash', 'contact:Zoe Quist', 'contact:ann@example.org',
//!   'contact:Émile Zola']` — uppercase before lowercase, accented last. Neither
//!   order is recomputed here: the index's row order **is** the returned order,
//!   because re-sorting would destroy `rank`.
//! * **P8 — the limit.** v1 computes `min(int(params.get("limit", 20)), 50)`
//!   inside the handler (`:192`). The Rust tool layer owns that clamp already
//!   (`capability.rs:108-110` for [`CONTACT_DEFAULT_LIMIT`] = 20 and
//!   `CONTACT_MAX_LIMIT` = 50, `capability.rs:2608-2618` for the clamp itself, and
//!   `cap_contacts` at `capability.rs:2636-2650` truncates and re-counts what the seam
//!   returns), and
//!   the seam takes no limit parameter. So this file asks the index with
//!   [`CONTACT_DEFAULT_LIMIT`] and counts only its own rows.
//! * **P9 — the index write.** `index_contacts` skips a blank `fn` and swallows a
//!   per-card exception at debug level (`:164-177`); `index_contact_profile`
//!   (`contact_resolver.py:28-42`, `contact_resolver.rs:28-42`) stores key
//!   `contact:{fn}` — the name **verbatim, not lowercased** — value
//!   `json.dumps(profile)`, source `carddav`. Live probe: after `monitor()` the
//!   stub recorded `[('carddav', 'Ann Devereux'), ('carddav', 'Ann Devereux')]`,
//!   i.e. one store per card per sync, with no dedup.
//! * **P10 — the monitor swallows and returns nothing.** `monitor(client) -> None`
//!   (`:179-182`), and `_monitor_carddav` (`capability.py:421-431`) opens a client,
//!   runs the monitor only `if client:`, and wraps the whole thing in
//!   `try/except Exception: logger.exception(...)`, discarding the value. So
//!   [`MailMonitor::sync`] returns [`Value::Null`] unconditionally, never an error
//!   object, and propagates nothing. That is the ruling and the code: not tidied.
//! * **P11 — `open_client` is the credential probe.** `DAVClient(url=…,
//!   username=…, password=…)` is built with **no timeout**, then
//!   `client.principal()`; any exception logs a warning and returns `None`
//!   (`:53-66`). Observed traffic: exactly one request, `PROPFIND /dav/ depth=0`,
//!   body asking for `<D:current-user-principal/>` and nothing else.
//! * **P12 — the collection URL is the URL as given.** When discovery finds nothing
//!   v1 builds `caldav.Calendar(client=client, url=str(client.url))` (`:88`) and
//!   `str(client.url)` is the constructor argument untouched — `repr` showed
//!   `URL(http://127.0.0.1:8752/dav/)`. The fake answered the principal probe with
//!   `current-user-principal → /dav/principals/me/` and the following `REPORT`
//!   still went to `/dav/`, so [`Session::base`] keeps the argument verbatim.
//! * **P13 — address-book discovery costs ZERO requests because the library has no
//!   address-book surface at all, in either version.** Measured on a live `Principal`
//!   object under **both** `caldav` trees:
//!   `hasattr(principal, 'addressbook_home_set')` → `False`,
//!   `hasattr(principal, 'addressbooks')` → `False`; reading either raises
//!   `AttributeError: 'Principal' object has no attribute …`; and
//!   `_get_address_books(principal)` returned `[]` after **0 requests**.
//!
//!   The zero comes from **a library code path that never runs**, not from the server
//!   and not from configuration: v1's two `try` blocks (`:299-320`) both raise
//!   `AttributeError` on the attribute fetch itself, before any request is built. The
//!   fake *would* have answered — it has an `addressbook-home-set` branch keyed on the
//!   property name in the request body, and it never saw that string. `str(client.url)`
//!   is what the collection leg uses instead (P12).
//!
//!   Grepping each installed tree settles it: `-rni addressbook --include=*.py` over
//!   `/opt/homebrew/lib/python3.11/site-packages/caldav` → **0** lines, and over
//!   `/Users/dylangrech/.chalie/venv/lib/python3.11/site-packages/caldav` → **0**
//!   lines; `class AddressBook` → 0 in both; the literal `addressbook-home-set` → 0
//!   in both; neither tree ships an `elements/` module for the carddav namespace
//!   (`elements/{__init__,base,cdav,dav,ical}.py`, no `carddav.py`). The 26
//!   case-insensitive hits for `addressbook|carddav|vcard` in 3.7.0 break down as 17
//!   in `discovery.py` (RFC 6764 DNS SRV / `.well-known` lookup, which v1 never
//!   calls), 6 in `testing/docker.py` (server descriptions), 2 in `davclient.py`
//!   (`:141` and `:653`, prose about the class) and 1 in `compatibility_hints.py`
//!   (`:2844`, prose about a 403). None of them is a property, a class or a method.
//!   Live on 3.7.0, `dir(Principal)` is home-shaped only for `calendar_home_set` and
//!   `calendar_user_address_set` — no address-book surface in either version.
//!
//!   So this port deliberately does **not** issue an `addressbook-home-set` propfind:
//!   reproducing v1 means reproducing the no-op, and adding the probe would cost one
//!   permanent extra `PROPFIND` per sync for a property v1's library cannot name.
//!   `address_books` keeps v1's shape (a list of collection URLs) so that when the
//!   library grows the property only that one function changes — that is where
//!   `DavWire::propfind(url, 0, &["{urn:ietf:params:xml:ns:carddav}addressbook-home-set"])`
//!   would go; `CARDDAV_NS` is already in `dav.rs`'s prefix table
//!   (`dav.rs:50`, `dav.rs:60`) and `read_multistatus` is public (`dav.rs:449`).
//! * **P14 — the sync request, byte for byte, and it moved between versions.**
//!   `Calendar.objects()` **is** `objects_by_sync_token` (`hasattr(Calendar,
//!   'vcard_objects')` → `False` in both trees; `collection.py:2776` is
//!   `objects = objects_by_sync_token` in 3.7.0) and it posts a `sync-collection`
//!   `REPORT` on the URL as given.
//!   *3.7.0, the contract*: `REPORT /dav/ Depth: 0`, body
//!   `<?xml version='1.0' encoding='utf-8'?>\r\n<D:sync-collection
//!   xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:sync-token></
//!   D:sync-token><D:sync-level>1</D:sync-level><D:prop><D:getetag/></D:prop>
//!   </D:sync-collection>` (222 B) — **token first, `Depth: 0`, and an empty token
//!   written as a pair of tags, not `<D:sync-token/>`**.
//!   *3.1.0*: `Depth: 1` and `<D:sync-level>1</D:sync-level><D:sync-token/>`, i.e.
//!   level first, self-closed token (208 B).
//!   The property list is **`getetag` alone** in both — the sync leg asks for no card
//!   data, which is why every contact costs a second `GET` (P16). `sync_collection_body`
//!   reproduces the 3.7.0 order in `dav.rs`'s house style (`<?xml version="1.0"
//!   encoding="utf-8"?>\n` and lower-case prefixes, as `propfind_body` emits at
//!   `dav.rs:559-566`); the unused `c:` declaration is kept because v1 declares it.
//!   Because the depth is part of the contract, the sync leg rides
//!   `DavWire::report_at(url, 0, &body)` (`dav.rs:275-281`); `report` pins `Depth: 1`
//!   and now delegates to it (`dav.rs:266-268`). See [`CarddavContacts::sync_report`].
//! * **P15 — a refused sync `REPORT`: v1 may retry, and the retry never yields a
//!   contact.** 3.7.0 *does* still have the fallback — `collection.py:2726` catches
//!   `(ReportError, DAVError)` from the sync leg and falls through to `search()`
//!   (`collection.py:2744`), and a `404` qualifies because `NotFoundError` **is** a
//!   `DAVError` (`lib/error.py:289`, `:106`). It posts a **`calendar-query` at
//!   `Depth: 1`** with a bare `VCALENDAR` comp-filter — no `VEVENT`, so
//!   `dav.rs::calendar_query` is the wrong shape for it — asking `calendar-data` +
//!   `getetag` + `schedule-tag` (250 B; 3.1.0: same root, same filter, same depth,
//!   `calendar-data` only, 221 B).
//!
//!   Whether it gets that far turns on the **refusal body**, which is where a
//!   one-request transcript comes from. Measured with `/private/tmp/cdv-probe/shape.py`
//!   on the shipped venv: five refusals of the sync `REPORT`, every other `REPORT`
//!   answered `207` with a real vCard inline.
//!
//!   | refusal of the sync `REPORT` | `REPORT`s sent | contacts |
//!   |---|---|---|
//!   | `404`, `<?xml version='1.0'?><d:error/>` — `d:` undeclared | **1**, depth 0 | 0 |
//!   | `404`, `<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>` | 3: d0, d1, multiget | 0 |
//!   | `404`, empty body | 3 | 0 |
//!   | `404`, HTML body | 3 | 0 |
//!   | `405`, `<error><description>…` with no prefix | 3 | 0 |
//!
//!   The lone no-retry shape is the one no server sends: an XML declaration whose `d:`
//!   prefix is never bound makes lxml raise a *parse* error, which v1's own warning
//!   carried verbatim — `Namespace prefix d on error is not defined, line 1, column 30
//!   (<string>, line 1)` — and that is not a `DAVError`, so it escapes
//!   `collection.py:2726` and v1's per-book `except Exception: continue`
//!   (`carddav_handler.py:91-97`) ends the leg. A hand-written fake's malformed body,
//!   not 3.7.0 removing the fallback.
//!
//!   The finding that decides the port is the last column: answering the
//!   `calendar-query` with a valid vCard in `<c:calendar-data>` gave **0 objects on
//!   3.7.0 and 0 on 3.1.0**, while the identical reply holding a
//!   `BEGIN:VCALENDAR…VEVENT` gave **1 object**, class `Event` — `search()` parses
//!   `calendar-data` as iCalendar, so a vCard cannot survive it. 3.7.0 then chases the
//!   href once more with a `calendar-multiget` (`Depth` header absent) and gets the
//!   same nothing. So on every refusal shape v1 indexes **zero** contacts and pays two
//!   extra round-trips to learn it. This port treats a refusal as v1's
//!   `logger.warning` plus `continue` (P18) and stops, and builds no `calendar-query`
//!   body at all: the outcome is v1's on every shape, the traffic is a third of it.
//!   Divergence D9 records the traffic, which is the only difference.
//! * **P16 — the card body comes from a `GET`.** `_extract_vcard_data` prefers a
//!   nonexistent `vcard_to_string`, then `.data`, calling `.load()` when empty
//!   (`:330-340`). Observed after a sync reply of two hrefs with etags only:
//!   `GET /dav/cards/one.vcf`, `GET /dav/cards/two.vcf`, each answered
//!   `text/vcard`. `card_data` is that same preference: inline entry data first
//!   (`DavEntry::data` reads `calendar-data` and also
//!   `{urn:ietf:params:xml:ns:carddav}address-data`, `dav.rs:200-203`), then
//!   `GET` of `join_url(book, href)`; an empty reply means no card.
//! * **P17 — credentials go on the wire differently.** The fake never saw an
//!   `Authorization` header on the unchallenged probe requests (requests attaches
//!   Basic only after a `401`, and the fake answers `207`), while
//!   `DavWire::with_auth` sends it eagerly on every request (`dav.rs:418-427`).
//!   Left alone: that is `dav.rs`'s behaviour, not this file's, and a real server
//!   challenges.
//! * **P18 — v1's logging has no counterpart here.** The `mail` seam has no logger
//!   (no `log::` or `tracing::` call anywhere in `mail/*.rs`), so v1's
//!   `logger.warning("[carddav] could not fetch cards from address book: %s")` and
//!   its siblings become silent `continue`s. Nothing else about control flow moves.
//! * **P19 — `profiles()` is a re-fetch, not a replay.** v1's only
//!   `Vec<Map<String, Value>>` producer is `sync_contacts`, which takes a live
//!   client; the frozen [`ContactSource::profiles`] takes no credentials, so it runs
//!   the same leg against the [`Session`] a previous `open` or `sync` left behind,
//!   and returns an empty vec with no traffic when there is none. The tool layer
//!   never calls it (`capability.rs` has no `profiles()` call site, and its own
//!   `FakeContacts::profiles` returns `Vec::new()`), so the divergence stops here.
//! * **P20 — a `GET` served with the wrong type is retried as a `calendar-multiget`.**
//!   On the success leg the fake answered `GET /dav/cards/*.vcf` with the vCard bytes.
//!   Typed `text/vcard; charset=utf-8` → 3 requests (`REPORT`, `GET`, `GET`) and 2
//!   contacts. Typed `application/xml; charset=utf-8` → 5 requests: each `GET` is
//!   followed by `REPORT /dav/` with body `<C:calendar-multiget …><D:prop>
//!   <C:calendar-data/><D:getetag/><C:schedule-tag/></D:prop><D:href>/dav/cards/
//!   one.vcf</D:href></C:calendar-multiget>` and **no Depth header at all**, and the
//!   sync yields 0 contacts. Both library versions do this (3.1.0 measured on the same
//!   script), so it is not a version delta — but `DavWire::get` accepts any `200`
//!   without looking at `Content-Type` (`dav.rs:285-297`), so this file cannot lose a
//!   card the way v1 does; divergence D10.
//!
//! # Divergences
//!
//! * **D1 — `profiles()` has no v1 counterpart** (P19). It is bound to
//!   `sync_contacts`, so it re-reads the collection against the stored [`Session`]
//!   rather than replaying a sync, and returns nothing when no `open` has happened.
//!   The registration hazard that follows is stated, not solved, here: no seam method
//!   but [`MailMonitor::sync`] carries credentials, so a caller that reaches
//!   `profiles()` before any `open` gets an empty `Vec` and zero traffic, and DAV-derived
//!   contacts never reach the graph until the monitor leg runs. The composition root
//!   must call [`CarddavContacts::open`] (v1's connect legs, `capability.py:198-205`,
//!   `:308-315`, `:394`) before it reads profiles, or accept the empty answer.
//! * **D2 — a timeout exists here** (P11). v1 lets the library wait forever; a
//!   [`DavWire`] needs a deadline, so [`DAV_TIMEOUT`] is `dav.rs`'s own working
//!   value. Only the sync legs are affected; the two read legs never hit the wire.
//! * **D3 — credentials go out eagerly** (P17), because that is `DavWire::with_auth`
//!   and this file does not own it.
//! * **D4 — v1's five `logger.*` calls are silent** (P18): there is no logger in this
//!   seam. The failure text `fetch_book` produces is kept in `cards`' second element
//!   so a future log has something to print.
//! * **D5 — address-book discovery stays a no-op** (P13). If the library ever grows
//!   `Principal.addressbook_home_set`, `address_books` is the one function to change,
//!   and `DavWire::propfind(book, 0, &["{urn:ietf:params:xml:ns:carddav}addressbook-home-set"])`
//!   plus `collections` already carry it.
//! * **D6 — XML house style** (P14): the `sync-collection` body declares its prefixes
//!   lower-case with a double-quoted declaration, the way `propfind_body` emits,
//!   instead of v1's `<?xml version='1.0' …?>\r\n<D:…`. Semantically the same
//!   request; the unused `c:` declaration is kept because v1 sends it.
//! * **D7 — the scan leg is a search for the empty string.** `ContactIndex` has no
//!   "rows by key ascending" method, so a blank query calls
//!   `search("", CONTACT_DEFAULT_LIMIT)` (P4). The index implementation — the other
//!   lane — must render an empty query as v1's
//!   `ContactRow.live().order_by("key ASC").limit(n)` table scan and never as an FTS5
//!   match, which is a syntax error on a blank string (P6).
//! * **D8 — no error objects from the wire.** The error rule's `{"error": …}` shape is
//!   only produced here for v1's two literals (P5). Nothing else in v1 can fail into a
//!   handler result: the read legs do no I/O beyond a port whose `search` cannot error
//!   (P4), and every wire failure belongs to the monitor leg, which v1 swallows (P10).
//!
//! * **D9 — a refused sync leg stops at the refusal, where v1 retries.** v1 posts up
//!   to two more `REPORT`s there and indexes nothing from them on either library tree,
//!   because `search()` parses the returned `calendar-data` as iCalendar and a vCard
//!   fails that parse — `0 objects` for a real vCard, `1 object` for a `VEVENT` in the
//!   same reply (P15). This file sends neither retry, so the user-visible outcome is
//!   v1's on every refusal shape at a third of the traffic. Deliberately not a
//!   one-line copy of `collection.py:2744`: `fetch_book` has no fallback arm at all now,
//!   so restoring exact traffic needs a new bare-`VCALENDAR` query body — the depth
//!   half has since arrived (`DavWire::report_at`, `dav.rs:275`, D11).
//! * **D10 — no `Content-Type` gate on a `GET`.** v1's library rejects a vCard served
//!   as `application/xml` and re-asks with a per-object `calendar-multiget` before
//!   giving up (P20); `DavWire::get` takes any `200` body at face value
//!   (`dav.rs:285-297`). A correctly typed server never shows the difference.
//! * **D11 — the sync leg rides `dav.rs` at an explicit depth.** `DavWire::report`
//!   hardcoded `Depth: 1`, which was right for `caldav` 3.1.0 and is wrong for the
//!   3.7.0 the product runs (P14), so the seam grew `report_at(url, depth, body)` and
//!   `report` now delegates to it at `Depth: 1` (`dav.rs:266-281`). An earlier draft
//!   of this file spliced its own `Authorization: Basic` header to get around the
//!   closed seam — a second copy of a credential encoder inside a contact handler, in
//!   a module that indexes other people's addresses. The seam moved instead.
//! * **D12 — the URL arrives final.** v1 substitutes the account address into the
//!   `{username}` token at `capability.py:157, 199, 309, 393, 423`; that substitution
//!   now lives in `mail/connect.rs` (`VaultImap::resolve_with`, `12e72559`) for both
//!   DAV fields, so `open` treats its `url` as a finished URL and never rewrites it.
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::capabilities::contact_resolver::{
    ContactIndex, index_contact_profile, parse_contact_row, resolve,
};
use crate::capabilities::ports::{ContactSource, HttpFetch};

use super::capability::{CONTACT_DEFAULT_LIMIT, MailMonitor, SOURCE_CARDDAV};
use super::dav::{CALDAV_NS, DAV_NS, DavEntry, DavWire, join_url};
use super::vcard::parse_vcard;

/// v1 gives the client no timeout at all (`:57-59`, P11) and the library default
/// — no deadline — applies. A [`DavWire`] must be handed one, so this takes
/// `dav.rs`'s own working value; divergence D2.
const DAV_TIMEOUT: Duration = Duration::from_secs(10);

/// v1's literal, `:221`.
const ERR_IDENTIFIER: &str = "identifier is required";
/// v1's literal, `:225`.
const ERR_NOT_FOUND: &str = "Contact not found";

/// The opened client, as v1 holds one per call site (`capability.py:394`,
/// `:424`): the URL as given (P12) plus the credentials to probe with.
struct Session {
    base: String,
    username: String,
    password: String,
}

/// The CardDAV half of the mail capability: an index-backed contact source, and
/// the monitor leg that feeds that index.
pub struct CarddavContacts {
    http: Arc<dyn HttpFetch>,
    index: Arc<dyn ContactIndex>,
    session: Mutex<Option<Session>>,
}

impl CarddavContacts {
    /// v1 constructs a `CarddavHandler` once (`capability.py:70`) and takes the
    /// client and the index as arguments; here the transport and the index are
    /// injected once and the client becomes the [`Session`].
    pub fn new(http: Arc<dyn HttpFetch>, index: Arc<dyn ContactIndex>) -> Self {
        Self {
            http,
            index,
            session: Mutex::new(None),
        }
    }

    /// v1 `open_client` (`:53-66`, P11): probe the principal, keep the client only
    /// if the probe answered, and store the URL as given rather than the principal
    /// href (P12).
    pub fn open(&self, url: &str, username: &str, password: &str) -> bool {
        let wire = self.wire(username, password);
        if wire.principal_url(url).is_err() {
            return false;
        }
        *self.line() = Some(Session {
            base: url.to_string(),
            username: username.to_string(),
            password: password.to_string(),
        });
        true
    }

    /// v1 `sync_contacts` (`:70-102`) followed by `_parse_cards` (`:104-117`).
    pub fn sync_contacts(&self) -> Vec<Map<String, Value>> {
        let (cards, _failure) = self.cards();
        parse_cards(&cards)
    }

    /// The wire half of `sync_contacts`: every raw vCard v1 would hand to
    /// `_parse_cards`, plus the last failure text v1 would have logged (P18).
    fn cards(&self) -> (Vec<String>, Option<String>) {
        let line = self.line();
        let Some(session) = line.as_ref() else {
            return (Vec::new(), None);
        };
        let mut cards = Vec::new();
        let mut failure = None;
        for book in address_books(session) {
            match self.fetch_book(session, book) {
                Ok(found) => cards.extend(found),
                Err(why) => failure = Some(why),
            }
        }
        (cards, failure)
    }

    /// v1 `index_contacts` (`:164-177`, P9): no `fn`, no row; a rejected write
    /// costs v1 a debug line and this file nothing.
    fn index_contacts(&self, contacts: &[Map<String, Value>]) {
        for contact in contacts {
            let named = contact
                .get("fn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if named.is_empty() {
                continue;
            }
            index_contact_profile(self.index.as_ref(), contact, SOURCE_CARDDAV);
        }
    }

    fn wire(&self, username: &str, password: &str) -> DavWire {
        DavWire::new(Arc::clone(&self.http), DAV_TIMEOUT).with_auth(username, password)
    }

    /// A poisoned session is still a session: v1 holds a plain attribute, so the
    /// worst a panic elsewhere can do here is leave a stale client behind.
    fn line(&self) -> MutexGuard<'_, Option<Session>> {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// v1 `_get_address_books` (`:299-320`) plus the direct-collection fallback
/// (`:85-92`). Discovery is a no-op on `caldav` 3.1.0 **and** 3.7.0 — neither
/// `Principal` has an address-book surface (P13) — so the list is always the single
/// collection URL the client was built with.
fn address_books(session: &Session) -> Vec<&str> {
    vec![session.base.as_str()]
}

/// v1 `_fetch_vcard_objects` + `_extract_vcard_data` (`:322-340`, P14-P16): the
/// sync `REPORT` asks for etags alone, so a listing is followed by one `GET` per
/// object unless the server volunteered the card body. A book that will not answer
/// at all is v1's `logger.warning` plus `continue` (P18).
impl CarddavContacts {
    /// One `REPORT` and nothing else: a refused sync ends the leg with no cards
    /// (P15, D9). `caldav` 3.7.0 does retry the refusal through `search()`
    /// (`collection.py:2726-2744`), but it parses that retry's `calendar-data` as
    /// iCalendar and drops every vCard in it, so the retry can only ever return an
    /// empty list (measured on all four refusal shapes). Paying two round-trips for
    /// a guaranteed zero is what this port declines to copy.
    fn fetch_book(&self, session: &Session, book: &str) -> Result<Vec<String>, String> {
        let wire = self.wire(&session.username, &session.password);
        let entries = self.sync_report(session, book)?;
        let mut cards = Vec::new();
        for entry in &entries {
            let Some(raw) = card_data(&wire, book, entry) else {
                continue;
            };
            if !raw.is_empty() {
                cards.push(raw);
            }
        }
        Ok(cards)
    }

    /// The `sync-collection` `REPORT`, posted at `Depth: 0` the way `caldav` 3.7.0
    /// posts it (P14) — the depth is part of the contract, so this rides
    /// [`DavWire::report_at`] rather than [`DavWire::report`], which pins `Depth: 1`
    /// for the calendar-query shape. Auth, the reply rule and the `multistatus` reader
    /// stay `dav.rs`'s, so this file builds no request of its own.
    fn sync_report(&self, session: &Session, url: &str) -> Result<Vec<DavEntry>, String> {
        self.wire(&session.username, &session.password)
            .report_at(url, 0, &sync_collection_body())
            .map_err(|why| why.to_string())
    }
}

/// The body `caldav` 3.7.0's `objects_by_sync_token` posts (P14): an empty sync
/// token written as a tag pair **before** `sync-level` 1, and `getetag` as the only
/// property asked for. 3.1.0 reversed the two elements and closed the token early.
fn sync_collection_body() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:sync-collection xmlns:d=\"{DAV_NS}\" \
         xmlns:c=\"{CALDAV_NS}\"><d:sync-token></d:sync-token><d:sync-level>1</d:sync-level>\
         <d:prop><d:getetag/></d:prop></d:sync-collection>"
    )
}

/// v1 `_extract_vcard_data` (`:330-340`, P16): inline data if the listing carried
/// it, otherwise one `GET` per href. The sync `REPORT` asks for `getetag` only, so
/// a server that keeps to its own property list costs one `GET` per contact; a
/// server that volunteers the card body costs none (P15, `inline` shape: one
/// request, no `GET`, one contact parsed).
fn card_data(wire: &DavWire, book: &str, entry: &DavEntry) -> Option<String> {
    if let Some(data) = entry.data() {
        return Some(data.to_string());
    }
    let url = join_url(book, &entry.href).ok()?;
    wire.get(&url).ok().map(|card| card.text)
}

/// v1 `_parse_cards` (`:104-117`) over `parse_vcard`: no `fn` and no `email` is not
/// a contact (P1), an unparseable card is skipped.
fn parse_cards(cards: &[String]) -> Vec<Map<String, Value>> {
    cards.iter().filter_map(|card| parse_vcard(card)).collect()
}

/// v1's `{"error": str(exc)}` shape (`capability.py:516` and friends): the only
/// rendering this layer is allowed to produce, and only for v1's two literals.
fn error<S: Into<String>>(reason: S) -> Value {
    let mut body = Map::new();
    body.insert("error".to_string(), Value::String(reason.into()));
    Value::Object(body)
}

/// `{ "contacts": [...], "count": n }` — the two keys v1's `list_contacts` returns
/// on both legs (P4), `count` recounting the rows actually kept.
fn listed(rows: Vec<Value>) -> Value {
    let count = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let mut body = Map::new();
    body.insert("contacts".to_string(), Value::Array(rows));
    body.insert("count".to_string(), Value::from(count));
    Value::Object(body)
}

impl ContactSource for CarddavContacts {
    /// v1 `list_contacts` (`:188-215`, P4). A query goes to the FTS leg; a blank
    /// one to the `key ASC` scan leg, which the index renders and this file does
    /// not order (P7). The limit is [`CONTACT_DEFAULT_LIMIT`] because the tool
    /// layer owns the clamp (P8).
    fn list(&self, query: Option<&str>) -> Value {
        let query = query.unwrap_or_default().trim();
        if !query.is_empty() {
            return listed(resolve(self.index.as_ref(), query, CONTACT_DEFAULT_LIMIT));
        }
        listed(
            self.index
                .search("", CONTACT_DEFAULT_LIMIT)
                .into_iter()
                .map(|row| parse_contact_row(&row.key, &row.value))
                .collect(),
        )
    }

    /// v1 `get_contact` (`:217-227`, P5): trim, one row, and the two literals.
    fn get(&self, identifier: &str) -> Value {
        let identifier = identifier.trim();
        if identifier.is_empty() {
            return error(ERR_IDENTIFIER);
        }
        match resolve(self.index.as_ref(), identifier, 1)
            .into_iter()
            .next()
        {
            Some(contact) => {
                let mut body = Map::new();
                body.insert("contact".to_string(), contact);
                Value::Object(body)
            }
            None => error(ERR_NOT_FOUND),
        }
    }

    /// The profiles of the open collection (P19): exactly what v1's `monitor`
    /// would have handed to `index_contacts`.
    fn profiles(&self) -> Vec<Map<String, Value>> {
        self.sync_contacts()
    }
}

impl MailMonitor for CarddavContacts {
    /// v1 `monitor(client)` behind `_monitor_carddav` (`capability.py:421-431`,
    /// P10): open, sync, index, discard the result, let nothing escape. A failed
    /// open leaves no session, so the sync leg finds nothing to read and no contact
    /// is indexed; a wire failure mid-sync simply yields fewer cards.
    fn sync(&self, url: &str, username: &str, password: &str) -> Value {
        self.open(url, username, password);
        let contacts = self.sync_contacts();
        if !contacts.is_empty() {
            self.index_contacts(&contacts);
        }
        Value::Null
    }

    /// v1 `open_client` (`carddav_handler.py:53-66`): the principal PROPFIND *is* the
    /// credential check, and its failure is the verdict `capability.py:204` consumes.
    /// The sync leg above throws the same verdict away because v1's monitor leg throws
    /// it away; this one returns it, because v1's probe leg keeps it.
    fn probe(&self, url: &str, username: &str, password: &str) -> Option<bool> {
        Some(self.open(url, username, password))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::contact_resolver::ContactRow;
    use crate::capabilities::ports::{HttpReply, HttpRequest, Method, TransportError};

    const CARD_ANN: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:u1\r\nFN:Ann Devereux\r\n\
        N:Devereux;Ann;;;\r\nEMAIL;TYPE=WORK:ann@acme.example\r\n\
        TEL;TYPE=CELL,VOICE,PREF:+35679871122\r\nORG:Acme;;RnD\r\nTITLE:CTO\r\n\
        NICKNAME:Annie\r\nEND:VCARD\r\n";
    const CARD_BO: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:u2\r\nFN:Bo Voss\r\n\
        EMAIL;TYPE=HOME:bo@home.example\r\nEND:VCARD\r\n";
    const ANN_PROFILE: &str = "{\"uid\":\"u1\",\"fn\":\"Ann Devereux\",\"given_name\":\"Ann\",\"family_name\":\
         \"Devereux\",\"nickname\":\"Annie\",\"emails\":[{\"value\":\"ann@acme.example\",\
         \"type\":\"work\"}],\"phones\":[{\"value\":\"+35679871122\",\"type\":\"cell\"}],\
         \"org\":\"Acme RnD\",\"title\":\"CTO\"}";
    const BO_PROFILE: &str = "{\"uid\":\"u2\",\"fn\":\"Bo Voss\",\"given_name\":\"\",\"family_name\":\"\",\
         \"nickname\":\"\",\"emails\":[{\"value\":\"bo@home.example\",\"type\":\"home\"}],\
         \"phones\":[],\"org\":\"\",\"title\":\"\"}";
    const PLAIN_ROW: &str = "Ann Devereux";
    const HREF_ONE: &str = "/dav/cards/one.vcf";
    const HREF_TWO: &str = "/dav/cards/two.vcf";

    fn multistatus(responses: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<d:multistatus xmlns:d=\"{DAV_NS}\" \
             xmlns:c=\"{CALDAV_NS}\">{responses}</d:multistatus>"
        )
    }

    fn response(href: &str, props: &str) -> String {
        format!(
            "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop>\
             <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
        )
    }

    fn etags() -> String {
        format!(
            "{}{}",
            response(HREF_ONE, "<d:getetag>\"e1\"</d:getetag>"),
            response(HREF_TWO, "<d:getetag>\"e2\"</d:getetag>")
        )
    }

    fn inline(href: &str, etag: &str, card: &str) -> String {
        response(
            href,
            &format!("<d:getetag>{etag}</d:getetag><c:calendar-data>{card}</c:calendar-data>"),
        )
    }

    /// One recorded request, in the order the seam sent it.
    #[derive(Clone, Debug)]
    struct Call {
        method: String,
        url: String,
        depth: String,
        body: String,
    }

    /// What the fake DAV server answers with.
    #[derive(Clone)]
    struct Script {
        principal: u16,
        sync: u16,
        sync_body: String,
        query: u16,
        query_body: String,
        card: u16,
        garbage_one: bool,
    }

    impl Default for Script {
        fn default() -> Self {
            Self {
                principal: 207,
                sync: 207,
                sync_body: multistatus(&etags()),
                query: 404,
                query_body: String::new(),
                card: 200,
                garbage_one: false,
            }
        }
    }

    struct Wire {
        calls: Mutex<Vec<Call>>,
        script: Mutex<Script>,
    }

    impl Wire {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                script: Mutex::new(Script::default()),
            }
        }

        fn edit(&self, change: impl FnOnce(&mut Script)) {
            {
                let mut script = self.script.lock().unwrap_or_else(|p| p.into_inner());
                change(&mut script);
            }
        }

        fn transcript(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .map(|call| format!("{} {}", call.method, call.url))
                .collect()
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap_or_else(|p| p.into_inner()).clone()
        }

        fn reply(status: u16, text: &str) -> HttpReply {
            let mut reply = HttpReply::ok_json(status, Value::Null);
            reply.text = text.to_string();
            reply
        }
    }

    impl HttpFetch for Wire {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            let method = match request.method {
                Method::Get => "GET",
                Method::Post => "POST",
                Method::Put => "PUT",
                Method::Delete => "DELETE",
                Method::Propfind => "PROPFIND",
                Method::Report => "REPORT",
                _ => "OTHER",
            };
            let call = Call {
                method: method.to_string(),
                url: request.url.clone(),
                depth: request
                    .headers
                    .get("Depth")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                body: request
                    .raw
                    .as_ref()
                    .map(|raw| raw.text.clone())
                    .unwrap_or_default(),
            };
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(call.clone());
            let script = self
                .script
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if call.method == "PROPFIND" && call.body.contains("current-user-principal") {
                return Ok(Wire::reply(
                    script.principal,
                    &multistatus(&response(
                        "/dav/",
                        "<d:current-user-principal><d:href>/dav/principals/me/\
                         </d:href></d:current-user-principal>",
                    )),
                ));
            }
            if call.method == "REPORT" && call.body.contains("sync-collection") {
                return Ok(Wire::reply(script.sync, &script.sync_body));
            }
            if call.method == "REPORT" && call.body.contains("calendar-query") {
                return Ok(Wire::reply(script.query, &script.query_body));
            }
            if call.method == "GET" && script.card == 200 && !call.url.ends_with(".vcf") {
                return Ok(Wire::reply(404, ""));
            }
            if call.method == "GET" {
                let card = if call.url.ends_with("one.vcf") {
                    if script.garbage_one {
                        "this was never a vcard"
                    } else {
                        CARD_ANN
                    }
                } else {
                    CARD_BO
                };
                return Ok(Wire::reply(script.card, card));
            }
            Ok(Wire::reply(405, ""))
        }
    }

    /// The index v1 keeps in `data_graph`: rows keyed `contact:…`. The search
    /// stands in for FTS5 (P6, P7) by answering a case-folded substring of the key
    /// or of the stored value, in stored order — enough to prove which leg this
    /// seam asks for and with what limit.
    #[derive(Default)]
    struct Index {
        rows: Mutex<Vec<(String, String)>>,
        looked: Mutex<Vec<(String, usize)>>,
    }

    impl Index {
        fn profile(&self, key: &str, value: &str) {
            let _ = self.store(key, value, SOURCE_CARDDAV);
        }

        fn keys(&self) -> Vec<String> {
            self.rows
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .map(|(key, _)| key.clone())
                .collect()
        }

        fn looked_up(&self) -> Vec<(String, usize)> {
            self.looked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        }
    }

    impl ContactIndex for Index {
        fn store(&self, key: &str, value: &str, _source: &str) -> Result<(), String> {
            self.rows
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((key.to_string(), value.to_string()));
            Ok(())
        }

        fn search(&self, query: &str, limit: usize) -> Vec<ContactRow> {
            self.looked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((query.to_string(), limit));
            let needle = query.to_lowercase();
            let rows = self.rows.lock().unwrap_or_else(|p| p.into_inner());
            rows.iter()
                .filter(|(key, value)| {
                    query.is_empty()
                        || key.to_lowercase().contains(&needle)
                        || value.to_lowercase().contains(&needle)
                })
                .take(limit)
                .map(|(key, value)| ContactRow {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect()
        }
    }

    fn seams() -> (Arc<Wire>, Arc<Index>, CarddavContacts) {
        let wire = Arc::new(Wire::new());
        let index = Arc::new(Index::default());
        let source = CarddavContacts::new(
            Arc::clone(&wire) as Arc<dyn HttpFetch>,
            Arc::clone(&index) as Arc<dyn ContactIndex>,
        );
        (wire, index, source)
    }

    fn text(value: &Value, key: &str) -> String {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn a_sync_reports_gets_every_card_and_indexes_them_by_name() {
        let (wire, index, source) = seams();
        let reply = source.sync("http://dav.invalid/dav/", "me@example.org", "pw");
        assert_eq!(reply, Value::Null, "P10: v1's monitor returns None");
        assert_eq!(
            wire.transcript(),
            vec![
                "PROPFIND http://dav.invalid/dav/",
                "REPORT http://dav.invalid/dav/",
                "GET http://dav.invalid/dav/cards/one.vcf",
                "GET http://dav.invalid/dav/cards/two.vcf",
            ],
            "P11, P12, P14, P16: one principal probe, one sync report on the URL as \
             given, then one GET per listed object"
        );
        assert_eq!(
            index.keys(),
            vec![
                "contact:Ann Devereux".to_string(),
                "contact:Bo Voss".to_string()
            ],
            "P9, P19: keyed by the card's FN verbatim, in collection order"
        );
    }

    #[test]
    fn the_sync_request_is_v1s_body_at_depth_zero() {
        let (wire, _index, source) = seams();
        source.sync("http://dav.invalid/dav/", "me", "pw");
        let calls = wire.calls();
        let report = calls
            .iter()
            .find(|call| call.method == "REPORT")
            .expect("the sync leg must be a REPORT");
        assert_eq!(report.depth, "0", "P14: caldav 3.7.0 posts Depth 0");
        assert_eq!(
            report.body,
            format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:sync-collection \
                 xmlns:d=\"{DAV_NS}\" xmlns:c=\"{CALDAV_NS}\"><d:sync-token></d:sync-token>\
                 <d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"
            ),
            "P14: token before level, and getetag is the only property 3.7.0 asks for"
        );
        let probe = calls
            .iter()
            .find(|call| call.method == "PROPFIND")
            .expect("the credential probe must be a PROPFIND");
        assert_eq!(probe.depth, "0", "P11: the principal probe is depth 0");
        assert!(
            probe.body.contains("<d:current-user-principal/>"),
            "P11: and asks for nothing else: {}",
            probe.body
        );
        assert_eq!(
            calls.len(),
            4,
            "P13: no addressbook-home-set propfind, P16: two GETs"
        );
    }

    #[test]
    fn an_inline_card_needs_no_get() {
        let (wire, index, source) = seams();
        wire.edit(|script| {
            script.sync_body = multistatus(&format!(
                "{}{}",
                inline(HREF_ONE, "\"e1\"", CARD_ANN),
                response(HREF_TWO, "<d:getetag>\"e2\"</d:getetag>")
            ));
        });
        source.sync("http://dav.invalid/dav/", "me", "pw");
        assert_eq!(
            wire.transcript(),
            vec![
                "PROPFIND http://dav.invalid/dav/",
                "REPORT http://dav.invalid/dav/",
                "GET http://dav.invalid/dav/cards/two.vcf",
            ],
            "P16: only the entry with no inline data is chased with a GET"
        );
        assert_eq!(
            index.keys(),
            vec![
                "contact:Ann Devereux".to_string(),
                "contact:Bo Voss".to_string()
            ],
            "P16: the inline card and the fetched one both index"
        );
    }

    #[test]
    fn a_refused_sync_leg_sends_nothing_further() {
        let (wire, index, source) = seams();
        // The fake is primed to answer a calendar-query with a usable card, so a
        // retry here would be visible and would index something. v1's retry yields
        // no card at all (P15), so this port must not make it.
        wire.edit(|script| {
            script.sync = 404;
            script.query = 207;
            script.query_body = multistatus(&inline(HREF_TWO, "\"e2\"", CARD_BO));
        });
        let reply = source.sync("http://dav.invalid/dav/", "me", "pw");
        assert_eq!(reply, Value::Null, "P10: the monitor leg stays silent");
        assert_eq!(
            wire.transcript(),
            vec![
                "PROPFIND http://dav.invalid/dav/",
                "REPORT http://dav.invalid/dav/",
            ],
            "P15: a refused sync is v1's warning plus continue, not a second REPORT"
        );
        assert!(
            !wire
                .calls()
                .iter()
                .any(|call| call.body.contains("calendar-query")),
            "D9: no calendar-query body leaves this file"
        );
        assert!(
            index.keys().is_empty(),
            "P15: v1 indexes nothing on this leg, so we must not index either"
        );
    }

    #[test]
    fn a_failed_open_indexes_nothing_and_says_nothing() {
        let (wire, index, source) = seams();
        wire.edit(|script| script.principal = 500);
        let reply = source.sync("http://dav.invalid/dav/", "me", "pw");
        assert_eq!(reply, Value::Null, "P10: a broken server is still silence");
        assert_eq!(
            wire.transcript(),
            vec!["PROPFIND http://dav.invalid/dav/"],
            "P11: a refused probe stops the run before any REPORT"
        );
        assert!(index.keys().is_empty(), "P10: nothing is indexed");
        assert!(
            source.profiles().is_empty(),
            "P19: no session, so no profiles and no second probe"
        );
        assert_eq!(wire.transcript().len(), 1);
    }

    #[test]
    fn a_broken_card_is_skipped_and_its_neighbour_survives() {
        let (wire, index, source) = seams();
        wire.edit(|script| script.garbage_one = true);
        source.sync("http://dav.invalid/dav/", "me", "pw");
        assert_eq!(
            index.keys(),
            vec!["contact:Bo Voss".to_string()],
            "P1: a card v1 cannot parse is dropped, the rest of the book is kept"
        );
    }

    #[test]
    fn profiles_are_the_parsed_collection_and_each_sync_reindexes() {
        let (wire, index, source) = seams();
        assert!(
            source.profiles().is_empty(),
            "P19: with no session there is nothing to read"
        );
        assert_eq!(
            wire.transcript(),
            Vec::<String>::new(),
            "P19: and no request is made for it"
        );
        assert!(source.open("http://dav.invalid/dav/", "me", "pw"));
        let profiles = source.profiles();
        assert_eq!(profiles.len(), 2, "P19: one map per card, collection order");
        let mut keys: Vec<&str> = profiles[0].keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "emails",
                "family_name",
                "fn",
                "given_name",
                "nickname",
                "org",
                "phones",
                "title",
                "uid"
            ],
            "P1: exactly v1's nine keys"
        );
        let ann = Value::Object(profiles[0].clone());
        assert_eq!(text(&ann, "fn"), "Ann Devereux");
        assert_eq!(text(&ann, "uid"), "u1");
        assert_eq!(text(&ann, "given_name"), "Ann", "P2: N split");
        assert_eq!(text(&ann, "family_name"), "Devereux", "P2");
        assert_eq!(
            text(&ann, "org"),
            "Acme RnD",
            "P2: ORG joined, empties dropped"
        );
        assert_eq!(
            text(&ann["emails"][0], "type"),
            "work",
            "P3: EMAIL;TYPE=WORK"
        );
        assert_eq!(
            text(&ann["phones"][0], "type"),
            "cell",
            "P3: the first TYPE token only — PREF is not a thing in v1"
        );
        let before = wire.transcript().len();
        source.sync("http://dav.invalid/dav/", "me", "pw");
        assert!(
            wire.transcript().len() > before,
            "P19: profiles() hits the wire again rather than replaying"
        );
        assert_eq!(
            index.keys(),
            vec![
                "contact:Ann Devereux".to_string(),
                "contact:Bo Voss".to_string()
            ],
            "P9: one store per contact per sync — v1 has no dedup"
        );
    }

    #[test]
    fn a_query_goes_to_the_index_with_the_default_limit() {
        let (_wire, index, source) = seams();
        index.profile("contact:Ann Devereux", ANN_PROFILE);
        index.profile("contact:Bo Voss", BO_PROFILE);
        let found = source.list(Some("  ann  "));
        assert_eq!(
            index.looked_up(),
            vec![("ann".to_string(), CONTACT_DEFAULT_LIMIT)],
            "P6, P8: trimmed query, default limit, no clamp here"
        );
        assert_eq!(found["count"], Value::from(1), "P4");
        let rows = found["contacts"].as_array().expect("contacts is a list");
        assert_eq!(
            text(&rows[0], "fn"),
            "Ann Devereux",
            "P5: the JSON row wins"
        );
        assert_eq!(text(&rows[0], "nickname"), "Annie");
    }

    #[test]
    fn a_blank_query_is_the_scan_leg_not_the_search_leg() {
        let (_wire, index, source) = seams();
        index.profile("contact:Ann Devereux", PLAIN_ROW);
        let found = source.list(None);
        assert_eq!(
            index.looked_up(),
            vec![("".to_string(), CONTACT_DEFAULT_LIMIT)],
            "P4, P6: v1 never hands FTS a blank string"
        );
        assert_eq!(
            found,
            listed(vec![parse_contact_row("contact:Ann Devereux", PLAIN_ROW)]),
            "P4, P7: the rows come back in the order the index gave them"
        );
        assert_eq!(text(&found["contacts"][0], "name"), "Ann Devereux");
        assert_eq!(text(&found["contacts"][0], "email"), "Ann Devereux");
        assert_eq!(found["count"], Value::from(1));
    }

    #[test]
    fn get_answers_with_one_row_or_with_v1s_two_literals() {
        let (_wire, index, source) = seams();
        index.profile("contact:Ann Devereux", ANN_PROFILE);
        index.profile("contact:Annabel Ash", ANN_PROFILE);
        let one = source.get("ann");
        assert!(
            one.get("contacts").is_none(),
            "P5: get answers a contact, not a list"
        );
        assert_eq!(
            text(&one["contact"], "fn"),
            "Ann Devereux",
            "P5: matches[0], the stored profile JSON read back (P9)"
        );
        for blank in ["", "   ", "\t"] {
            assert_eq!(text(&source.get(blank), "error"), ERR_IDENTIFIER, "P5");
        }
        assert_eq!(
            text(&source.get("nobody"), "error"),
            ERR_NOT_FOUND,
            "P5: no row, no contact"
        );
        assert_eq!(
            index.looked_up(),
            vec![("ann".to_string(), 1), ("nobody".to_string(), 1)],
            "P5: limit 1, and a blank identifier never reaches the index"
        );
    }

    #[test]
    fn the_probe_leg_answers_through_the_trait_and_costs_one_request() {
        // The capability layer holds the value as `Arc<dyn MailMonitor>`, so the verdict
        // has to arrive through the trait and not only through the inherent `open` above.
        // `None` here would be read by `leg_live` as "keep the flag" (divergence 1), which
        // is the whole reason this impl exists.
        let (wire, _index, source) = seams();
        let monitor: Arc<dyn MailMonitor> = Arc::new(source);
        assert_eq!(
            monitor.probe("http://dav.invalid/dav/", "me", "pw"),
            Some(true),
            "carddav_handler.py:53-66, capability.py:204: a principal PROPFIND that answers is v1's `client is not None`"
        );
        assert_eq!(
            wire.transcript(),
            vec!["PROPFIND http://dav.invalid/dav/"],
            "P11: the probe is one request — no REPORT, no indexing, no side effect"
        );

        let (wire, index, source) = seams();
        wire.edit(|script| script.principal = 401);
        let monitor: Arc<dyn MailMonitor> = Arc::new(source);
        assert_eq!(
            monitor.probe("http://dav.invalid/dav/", "me", "pw"),
            Some(false),
            "a refused credential answers false, never the `None` of a door that cannot answer"
        );
        assert!(
            index.keys().is_empty(),
            "and it indexes nothing while doing so"
        );
    }

    #[test]
    fn the_read_legs_never_reach_the_wire() {
        let (wire, _index, source) = seams();
        let found = source.list(Some("anything"));
        let one = source.get("anything");
        assert_eq!(wire.transcript(), Vec::<String>::new(), "P4");
        assert_eq!(found["count"], Value::from(0));
        assert_eq!(text(&one, "error"), ERR_NOT_FOUND);
    }
}
