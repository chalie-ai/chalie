//! The IMAP session: v1 `mail_capability/imap_handler.py:265-569`
//! (`ImapHandler`) plus the protocol-independent helpers at `:57-88`
//! (`_find_folder`, `_find_spam_folder`, `_find_drafts_folder`) and `:121-138`
//! (`_bodystructure_has_attachments`). It sits between two layers that are
//! already committed: [`ImapClient`] below, which speaks the protocol and is
//! what v1's `_ImapClient` protocol (`imap_handler.py:24-35`) became, and the
//! frozen [`crate::capabilities::ports::ImapSession`] seam above, which is what
//! the capability's five IMAP tool handlers (`capability.py:517,520,523,526,531`)
//! call. Everything the seam's doc gives to the capability — the watermark, the
//! account resolution, the tool parameter parsing — stays there; what is here is
//! the v1 handler's own choreography: which mailbox is selected, which FETCH
//! items are asked for, how a UID is read, what the returned JSON looks like.
//!
//! MIME work is not repeated here. [`parse_headers`], [`extract_body`],
//! [`attachment_meta`] and [`extract_attachments`] from [`super::mime_body`]
//! are the same functions v1 calls at `imap_handler.py:104`, `:150`, `:178`,
//! `:193`, and they are called exactly where v1 calls them. Dates come from
//! [`imap_date`] in [`super::imap_wire`], which is v1's `_imap_date` (`:83`).
//!
//! Out of scope, and deliberately not here — the SMTP half of the v1 file is a
//! sibling lane: `SmtpCreds` (`:38-45`), `build_outgoing_message` (`:234-262`,
//! including the `mimetypes.guess_type` sniff at `:255`) and `send_email`
//! (`:474-528`). Because the draft path at `:465` cannot be reached without that
//! builder, this file declares [`OutgoingMessage`] — one method, the bytes v1
//! would have appended — and takes it as a collaborator rather than rebuilding a
//! MIME message writer here.
//!
//! Deferred for a different reason, and not an SMTP gap: `understand`
//! (`:309-322`). It belongs to the capability stage, which calls it at
//! `capability.py:414` against the items this file's [`ImapHandler::ingest`
//!`] returns; it mutates those items in place and its last statement reaches the
//! contact index (`contact_resolver::index_person`, already ported). Two of its
//! three parts are here — the triage label ([`ImapHandler::triage_of`]) and the
//! thread fact (`is_thread`, in [`ImapHandler::listing`]) — and only the contact
//! indexing (`:317-322`) is missing, because the contact index is not a field
//! this layer is given.
//!
//! Shape of the type. v1's `ImapHandler` is stateless: it is handed a client per
//! call (`capability.py:498` `_run_imap`). The seam's methods take `&self`, and
//! [`ImapClient`]'s methods take `&mut self`, so the client lives in a
//! [`std::sync::Mutex`] and every seam method borrows it for its own sequence of
//! commands — the same single-threaded sequence v1 runs, guarded so one session
//! cannot interleave two. A poisoned guard is recovered rather than propagated:
//! only this module ever touches the client, so a panic elsewhere cannot leave
//! the IMAP conversation in a state the port has to reason about, and dropping
//! the session on a lock that outlived a panic would be a worse failure than
//! one more command on the socket.
//!
//! Probes. Everything below was run against CPython 3.14.6 (Homebrew,
//! `/opt/homebrew/bin/python3.14`, Clang 21.0.0) — the stdlib `email`, `uuid` and
//! `tempfile` of that interpreter, and the real v1 `imap_handler.py`, loaded from
//! source with `importlib` because that interpreter has no `yaml` and no
//! `werkzeug`, so `capabilities/__init__.py` and `services/filename_utils` cannot
//! import (probe 15). IMAPClient 4.3.0 was used out of the v1 tree, from
//! `/private/tmp/imcp` with `PYTHONPATH` — v1's own `imapclient` dependency is
//! not installed inside `~/dev/chalie-v1tip`, and `imaplib` is not a stand-in for
//! it: they disagree on FETCH trailers, on when `CAPABILITY` is sent, and on the
//! shape `select_folder` reports FLAGS in (wire probe 5). Where a claim comes
//! from reading a source file rather than from bytes observed at runtime it says
//! so.
//!
//! 1.  The v1 module's own numbers: `_INITIAL_DAYS = 7` (`:48`),
//!     `_SEARCH_LIMIT = 10` (`:54`), `_IMAP_FETCH_HEADER = b"RFC822.HEADER"`
//!     (`:56`). The ingest window is 7 days and the search cap is 10; the cap is
//!     a constant, not a parameter, on purpose (`:52-53`).
//! 2.  `_SPAM_NAMES` and `_DRAFTS_NAMES` (`:64-65`) hold exactly
//!     `{junk, spam, [gmail]/spam, bulk mail, spamverdacht}` and
//!     `{drafts, [gmail]/drafts, draft, entwürfe}` — both `set[str]`, already
//!     lower-case, membership-tested only, so their order is irrelevant.
//! 3.  `_find_folder` (`:67-73`) folds only the *folder* name
//!     (`name.lower() in names`): the candidate set is never folded, so
//!     `_find_folder(client, {"B"})` against folders `["a", "b"]` answers `None`.
//!     Matching is whole-name equality, not a substring or a prefix: folders
//!     `["INBOX", "Spam/2024"]` yield no spam folder while `["Bulk Mail"]` does,
//!     and `["Zjunk", "Aspam", "Bjunk"]` yield none at all. The name returned is
//!     verbatim — `["JUNK"]` answers `"JUNK"`, `["[Gmail]/Spam"]` answers
//!     `"[Gmail]/Spam"` — and it is what v1 then quotes into `UID MOVE`
//!     (`imap_handler.py:561`), so the port must not fold it either.
//! 4.  Case folding at the boundary of the ASCII that mail servers use:
//!     `"ENTWÜRFE".lower()` is `entwürfe` so it matches, `"İSPAM"` (U+0130) does
//!     not match `spam` because it folds to `i` + U+0307, and `"STRAße"` does not
//!     match `strasse`. Rust's `to_lowercase` agrees on all three, which the
//!     folder tests below assert.
//! 5.  `_find_folder` walks `list_folders()` in the order the server answered
//!     and returns the first match; v1 unpacks `(_flags, _delim, name)`
//!     (`:69`), i.e. the third element, which is [`Folder::name`] in the wire
//!     layer.
//! 6.  `_imap_date` (`:83-90`) takes only the first ten characters of the ISO
//!     string and returns the input unchanged when that is not a date —
//!     `_imap_date("nope")` is `"nope"`, `_imap_date("")` is `""`. The port's
//!     seam hands over epoch seconds instead, so no arbitrary string can reach
//!     the wire.
//! 7.  The two UID guards are not the same guard. `read_email` (`:394-395`) and
//!     `download_attachments` (`:430-431`) test falsiness — `not uid` is True for
//!     `None`, `""` and `0` but False for `"0"`, so the string `"0"` travels on
//!     to a FETCH and comes back as `"Email UID 0 not found"`. `manage_email`
//!     (`:531-533`) tests `uid is None` only, so `0` is a legitimate UID there.
//!     Through the seam every UID arrives as `&str`, so only `""` can be the
//!     falsy case; the port keeps both v1 messages, `uid is required` and `uid
//!     must be an integer`, on the handler that v1 uses them in.
//! 8.  `int()` is forgiving in ways `i64::from_str` is not: `int(" 42 ")` and
//!     `int("+42")` are 42, and so are `int("4_2")`, `int("١٢")` (Arabic-Indic)
//!     and `int(42.7)` (truncated); `int("42.7")`, `int("0x2a")` and `int("")`
//!     raise, and v1 replaces whatever CPython said with its own fixed text
//!     (`imap_handler.py:398`, `:434`, `:535`). The port trims and parses, so it
//!     agrees on ` 42 ` and `+42` and reports `4_2` and `١٢` as
//!     `uid must be an integer` — recorded at [`uid_of`].
//! 9.  v1's cap keeps the newest ids: `list(range(1, 21))[-10:]` is `11..=20`
//!     and a list shorter than the cap is returned whole (`:361`). Nothing above
//!     this layer caps it: [`ImapClient::search`] answers every id from every
//!     `* SEARCH` line in the order the server listed them (`imap_wire.rs:481-488`),
//!     pinned there by `search_returns_every_id_the_server_lists`. So the tail
//!     slice in [`ImapHandler::search_email`] is the only cap on the path, and a
//!     head slice here would drop the current mail and freeze the watermark that
//!     [`ImapHandler::ingest`] derives from the whole result (`:299-306`).
//! 10. Listing order is UID-descending and numeric, not lexical:
//!     `sorted({11: 0, 2: 0, 100: 0, 7: 0}, reverse=True)` is `[100, 11, 7, 2]`
//!     (`:366`).
//! 11. The listing result is exactly `{emails, count, query}` (`:389`) and each
//!     email is exactly `{uid, message_id, subject, from_name, from_addr, date,
//!     triage, is_thread, has_attachments}` (`:372-382`) — nine keys, no `to`, no
//!     `in_reply_to`, no body. The `query` echo carries only the filters the
//!     caller supplied (`:335-353`); when none were supplied v1 opens a 7-day
//!     window and echoes `date_from` as `%Y-%m-%d` of `utc_now() - 7 days`, with
//!     `utc_now()` UTC (`services/time_utils.py:21-22`, probed at utcoffset
//!     0:00:00) while the criterion beside it is `%d-%b-%Y` of the same instant.
//! 12. Watermark arithmetic (`:286-306`): `wm = watermark or 0`, so `None` and
//!     `0` are the same state; the criterion is `["UID", "6:*"]` for `wm = 5` and
//!     `["SINCE", "<7 days ago>"]` for `wm = 0`; every fetched uid `<= wm` is
//!     dropped even though the search excluded it; and when nothing new arrives
//!     the watermark returned is `wm or None`, i.e. `None` for a first cycle that
//!     found nothing and `wm` unchanged otherwise. `ingest` never raises: v1
//!     catches everything and returns `([], wm or None)` (`:305-307`).
//! 13. `_bodystructure_has_attachments` (`:121-138`) is a walk that answers True
//!     for any node whose *whole* lower-cased text is `attachment`, `filename`
//!     or `name`, over `bytes`, `str`, `tuple` and `list` nodes, and False for
//!     anything else — including `None`, `()`, `1234`, `["inline"]`. Probed
//!     shapes: `('text','plain',(),'id','d','7BIT',120,4)` → False;
//!     `('application','octet-stream',('filename','report.pdf'),None)` → True;
//!     `(…, ('attachment', ('filename','a.pdf')))` → True; the same shapes in
//!     `bytes` → unchanged; `('APPLICATION','PDF',('FILENAME','a.PDF'))` → True;
//!     a forwarded `message/rfc822` whose envelope subject is `'fwd: your name'`
//!     → False, so the comparison is whole-node equality, never a substring; and
//!     the single string `'attachment'` → True.
//! 14. What the wire layer hands that walk: `imap_wire.rs` re-renders a
//!     parenthesised FETCH item with its nesting intact and its quoted members
//!     still quoted — `("TEXT" ("PLAIN" ("CHARSET" "US-ASCII")) NIL)` — which is
//!     why scanning that text token by token is the same decision as walking
//!     imapclient's parsed nodes: atoms and quoted strings are the nodes v1
//!     tests, `(`/`)` are the tuples it recurses into, and numbers and `NIL` are
//!     the nodes it ignores. `FetchValue::Bytes` inside a group is rendered as
//!     lossy text (`imap_wire.rs:1105`, reached from `group_at` at `:1238`), the
//!     one shape where the two can drift.
//! 15. Package reality of the probe interpreter: `import imapclient` fails inside
//!     `~/dev/chalie-v1tip` — nothing in this checkout has installed it — so the
//!     oracle ran from `/private/tmp/imcp` (IMAPClient 4.3.0, read from
//!     `imapclient-4.3.0.dist-info`) against CPython 3.14.6. The v1 *module*
//!     itself still cannot be imported there for the `yaml`/`werkzeug` reason
//!     above, so probes 1-24 drive v1's own source text through `importlib`, and
//!     probe 13's walker is run on hand-built nodes; probe 29 shows those nodes
//!     are the shape imapclient really produces, so the two lines of evidence
//!     meet.
//! 16. `manage_email`'s rejection text (`:537`) is
//!     `operation must be one of: delete, mark_important, mark_read, move_to_spam`
//!     — the four names sorted and joined with `", "`, which is what the action
//!     registry below renders rather than a literal.
//! 17. Every manage operation selects `INBOX` read-write first (`:543`, `:548`,
//!     `:552`, `:556`) while ingest, search, read and attachment download select
//!     it read-only (`:288`, `:327`, `:401`, `:437`). That is a `SELECT` versus
//!     an `EXAMINE` (wire probe 5) and it decides whether the `STORE` of a manage
//!     operation is legal at all.
//! 18. `draft_email` (`:457-472`): `to`, `subject` and `body` are each stripped
//!     and all three are required (`to, subject, and body are required`); the
//!     folder is `_find_drafts_folder` and its absence is
//!     `No drafts folder found on this mail server`; the append carries the flags
//!     `[b"\\Draft", b"\\Seen"]` (`:468`) and no attachments (`:463-464` strips
//!     the key); success is `{success, to, subject, folder}`.
//! 19. The attachment directory (`:443`): `new_tmp_path(f"email_{uid}_{hex8}")`,
//!     and `services/tmp_storage.py:31-38` builds it as
//!     `os.path.join(os.path.realpath(tempfile.gettempdir()), "chalie_")` plus the
//!     suffix. Measured here: `gettempdir()` is
//!     `/var/folders/d3/…/T`, its `realpath` is `/private/var/folders/d3/…/T`, so
//!     the prefix is `/private/…` — the port canonicalises `env::temp_dir()` for
//!     the same reason.
//! 20. `uuid.uuid4().hex[:8]` is eight lower-case hex digits — a random suffix
//!     whose only job is that two concurrent downloads of the same UID do not
//!     share a directory. std has no RNG and this crate declares none, so the
//!     suffix is clock + counter hashed with `sha2` (already in the graph), the
//!     same stand-in `imap_wire.rs:842-864` and `capabilities/telegram/mod.rs`
//!     record against v1's `secrets`/`uuid` calls.
//! 21. `read_email` (`:415-424`) returns `{uid, message_id, subject, from_name,
//!     from_addr, date, body}` and adds `attachments` only when
//!     `attachment_meta` found some (`:425-426`); a missing message is
//!     `Email UID 7 not found` with the UID as an integer (`:403`).
//!     `download_attachments` (`:448`) returns `{files, uid, count}`.
//! 22. The header bytes fed to `parse_headers` differ per path: ingest and the
//!     listing feed the `RFC822.HEADER` literal (`:297`, `:367`), while read and
//!     attachment download feed the whole `RFC822` message and re-parse its
//!     headers from it (`:405`, `:441`). Same function, two different inputs;
//!     the listing additionally fetches `BODYSTRUCTURE` (`:364`) and ingest does
//!     not.
//! 23. `INTERNALDATE` is asked for by no v1 path at all — the string appears
//!     nowhere in `backend/` — so a listing carries the header `Date`, parsed by
//!     `mime_body::safe_date`, and no server-side date. There is no thread
//!     fingerprint to port either: `get_thread` exists nowhere in this v1
//!     revision, and the fingerprint range in the brief is the tail of
//!     `search_email` (`:361-390`) and the head of `read_email`. The thread fact
//!     v1 does have is `is_thread`, which is `bool(item.get("in_reply_to"))`
//!     (`:369`) — the angle-bracketed `In-Reply-To`, not a date.
//! 24. Triage comes from `mail_capability/email_triage.py:58-74`, reached from
//!     the listing at `:367-368` with the *full* header dict — which is why the
//!     `has_unsubscribe` short-circuit (`email_triage.py:59-60`) works there even
//!     though `has_unsubscribe` is not in the returned email object. In the port
//!     that classifier is the [`EmailTriage`] seam, whose `None` answer is the
//!     embedding model being unavailable (v1 has no such arm: the failure
//!     escapes and the handler's `except` turns the whole listing into an
//!     `error`); the port falls back to v1's initial `best_cat`
//!     (`email_triage.py:66`, `informational`), and [`ImapHandler::triage_of`]
//!     is where that fallback lives.
//! 25. The watermark is a UID comparison, not a date and not a position in the
//!     response: v1's criterion is `["UID", f"{wm + 1}:*"]` (`:292`), every
//!     fetched uid `<= wm` is dropped (`:300`) and the value handed back is
//!     `max(fetched) or wm` (`:303-306`). So the watermark is the *greatest* UID
//!     seen in the cycle whatever order the server listed them in: a cycle over
//!     `{11, 7, 2}` with `wm = 5` returns 11, and `max` of an empty cycle keeps
//!     `wm` — the `wm or None` at `:304` then reports `None` only for a first
//!     cycle that found nothing at all.
//! 26. `max(fetched)` (`:303`) is the keep-the-newest rule of probe 9 in a third
//!     shape, and it is not "the last entry": over v1's dict, insertion-ordered
//!     by the server's response, `max` picks the numerically greatest key. The
//!     port therefore takes [`Iterator::max`] of the parsed UIDs rather than a
//!     first or a last position in the FETCH map — newest-by-position is wrong in
//!     ascending order and wrong in descending order alike.
//! 27. A caller-supplied `date_from` is echoed verbatim while the criterion
//!     beside it is re-rendered — or not at all. v1 sends `_imap_date(date_from)`,
//!     which turns a `%Y-%m-%d` in the first ten characters into `%d-%b-%Y` and
//!     passes anything else through unchanged (`:83-88`, probe 6), and echoes
//!     `query["date_from"] = date_from` (`:345-347`): a string the server will
//!     reject is reported back to the caller as the filter that was applied. The
//!     port takes no date parameter at all (divergence below), so its only window
//!     is the fallback of probe 11, where echo and criterion are one instant
//!     rendered twice and cannot disagree.
//! 28. Body line endings are the policy's, not the port's: v1 reads the payload
//!     through `email.policy.default` and `get_content()` (`:151`, `:158`), and on
//!     CPython 3.14.6 a single-part `text/plain` carrying `Just text\r\n` answers
//!     `'Just text\r\n'` — the pair is kept — while in a multipart the CRLF before
//!     the next boundary is consumed as part of the delimiter, so that part answers
//!     `'plain'` with nothing after it. [`extract_body`] is the committed port of
//!     that rule; the read test below asserts the kept pair rather than assuming a
//!     stripped line.
//! 29. The BODYSTRUCTURE v1 walks is imapclient's, and it really is a tuple:
//!     `response_types.py:123` declares `class BodyData(_BodyDataType)` over
//!     `Tuple[...]`, so v1's `isinstance(node, (tuple, list))` branch (`:131`) does
//!     fire on it — the walk is not dead code. `BodyData.create` nests the parts of
//!     a multipart body in a **list** (`response_types.py:139-147`), which v1's same
//!     branch covers. Observed with 4.3.0 under CPython 3.14.6:
//!     `BodyData.create(((TEXT/PLAIN part), (APPLICATION/OCTET-STREAM with
//!     (FILENAME report.pdf)), MULTIPART, MIXED))` is `tuple == True`,
//!     `is_multipart == True`, part container `list[BodyData]`, and v1's walker
//!     answers True; a bare `("TEXT","PLAIN",NIL,NIL,NIL,"7BIT",12,4)` answers
//!     False; `("APPLICATION","PDF",("NAME","a.pdf"),NIL,NIL,"BASE64",90,1,"a.pdf",
//!     "attachment")` answers True. The parameter nodes arrive as tuples of
//!     **bytes** atoms, which is why v1 folds (`:126`, `:129`) and why the token
//!     scan of probe 14 decides the same thing on the wire's rendered text.
//!
//! Search-criterion probes, run for this path. Scripts kept out of the repo at
//!     `/private/tmp/oracle/v1/{p1_v1,p2_imapclient,p3_dates,p4_strptime}.py`
//!     and re-run against the oracle of probe 15 (CPython 3.14.6 at
//!     `/opt/homebrew/bin/python3.14`, IMAPClient 4.3.0 from `/private/tmp/imcp` on
//!     `PYTHONPATH`) before the code below was written; the answers quoted are what
//!     those runs printed.
//!  S1. `p1_v1.py`: the v1 module cannot be imported (`ModuleNotFoundError: No module
//!     named 'yaml'`), so `_imap_date` (`imap_handler.py:83-88`) was replicated from
//!     the source text and driven. First arm: `2026-12-01` → `01-Dec-2026`,
//!     `2026-12-01T09:30:00Z` → `01-Dec-2026`, `2026-1-5` → `05-Jan-2026`,
//!     `2026-12-1` → `01-Dec-2026`, `2026-12-01 extra` → `01-Dec-2026`,
//!     `0001-01-01` → `01-Jan-0001`, `1969-07-20` → `20-Jul-1969`,
//!     `9999-12-31` → `31-Dec-9999`, `2024-02-29` → `29-Feb-2024`. Second arm,
//!     untouched: `01-Dec-2026` → itself, `next week` → itself, `` → ``,
//!     `   ` → three spaces, `2026-13-01`, `2026-02-30`, `2026-12-32`, `2023-02-29`,
//!     `0000-01-01`, `26-12-01`, `  2026-12-01  ` → all themselves. The date must
//!     live inside the first ten characters: an eleven-character `2026-12-01 ` has a
//!     ten-character slice of `2026-12-01` and converts, while the
//!     nine-character `2026-1-5 ` does not.
//!  S2. `p2_imapclient.py`: IMAPClient 4.3.0's `_normalise_search_criteria` renders
//!     v1's list, in order, one space between items —
//!     `FROM a@b.c SUBJECT "Q4 report" TEXT invoice SINCE 01-Dec-2026 UNANSWERED` —
//!     with quoting from `_quoted.maybe` (`imapclient.py:1924-1940`): `a@b.c` bare,
//!     `Q4 report` quoted for its space, `o"brian@x.com` → `"o\"brian@x.com"`,
//!     `a\b@x.com` → `"a\\b@x.com"`, `""` → `""`. An empty criterion list is
//!     refused by the library itself: `InvalidCriteriaError: no criteria specified`,
//!     which is why v1's `if not criteria:` fallback (`:356-359`) is load-bearing and
//!     not cosmetic, and why [`ImapHandler::criteria`] can never hand the wire an
//!     empty list.
//!  S3. `p3_dates.py`: a v1 `datetime` in a date slot is formatted, not encoded —
//!     `["SINCE", datetime(2026, 12, 1, 9, 30)]` → `SINCE 01-Dec-2026`, so the hour,
//!     minute and second `utc_now()` carries are gone before the criterion leaves and
//!     the 7-day window begins at midnight UTC. A passthrough string with a space is
//!     quoted: `_imap_date("next week")` → `SINCE "next week"`. The ASCII guard's
//!     wording, which is what reaches v1's `except` as `str(exc)` (`:386`):
//!     `héllo` → `'ascii' codec can't encode character '\xe9' in position 1: ordinal
//!     not in range(128)`, `José@x.com` → the same at position 3, `ñ` → `\xf1` at 0,
//!     `日` → `\u65e5` at 0, `x😀y` → `\U0001f600` at 1, and a run is described as a
//!     range: `日本語` → `characters in position 0-2`, `aééfb` → `characters in
//!     position 1-2`. The index is inside the item being encoded, never inside the
//!     command line, and the escape width follows the code point.
//!  S4. `p4_strptime.py`: the field shapes that ten-character slice has to satisfy
//!     (`_strptime.py` builds `%Y` as exactly four digits, `%m` as
//!     `1[0-2]|0[1-9]|[1-9]` and `%d` as `3[01]|[12]\d|0[1-9]|[1-9]| [1-9]`, and the
//!     format has to consume the slice): `2026-1- 5` → `05-Jan-2026` — the one space
//!     `%d` allows is a leading one — while `2026-1-5 `, ` 2026-1-5`, `2026- 1-5`,
//!     `2026-12-1x`, `2026-0-1`, `26-12-1`, `12345-12-01`, `2026_1_5` and `0000-1-1`
//!     all fail (year 0 is outside CPython's calendar range), and `2026-12-01T2` and
//!     `0001-1-1` succeed.
//!
//! Divergences from v1 that this lane could not close, each repeated at the call
//! site it belongs to:
//!
//! - The seam's `limit` can only lower v1's cap, never lift it: v1's
//!   `_SEARCH_LIMIT` is deliberately not a parameter (`imap_handler.py:52-53`), so
//!   [`ImapHandler::search_email`] takes `min(limit, SEARCH_LIMIT)`.
//! - [`Search::Text`] is always quoted (`imap_wire.rs:406`, `:419-422`) where
//!   IMAPClient would send `TEXT invoice` bare (probe S2). A server reads both the
//!   same way; 3a's tests pin the rendering, so the port kept it and records it.
//! - A `MOVE` that fails for a reason other than a missing capability no longer
//!   falls back to copy + delete + expunge: v1's fallback is a bare `except`
//!   (`:560-565`) while the wire gates it on the `MOVE` capability probe (wire
//!   probe 14).
//! - `uid` strings with `_` separators or non-ASCII digits are rejected (probe 8).
//! - The `full` flag of [`ImapSession::read`] has no v1 counterpart: v1's
//!   `read_email` has one shape and always fetches `RFC822` (`:402`).
//! - The `dir` argument of [`ImapSession::attachments`] likewise has none: v1
//!   always builds its own temp directory (`:443`).
//! - The random suffix of that directory is not a UUID (probe 20).
//! - `Vec` iteration order: v1 walks the FETCH dict in server-response order
//!   (`:299`, `:366`), the port walks a `BTreeMap` in UID order; the listing
//!   re-sorts descending anyway, and the ingest items are the same set either
//!   way.
//! - A date filter that is not a date is refused here rather than sent. v1 hands
//!   `_imap_date`'s untouched second arm to the server (`:83-88`, `:345`, `:348`), which
//!   IMAPClient quotes and the server answers `BAD` (probe S3: `_imap_date("next
//!   week")` → `SINCE "next week"`), and v1's `except` turns that into
//!   `{"error": ...}` (`:386`). [`Search::Since`] and [`Search::Before`] carry epoch
//!   seconds and there is no arm for a free token — widening them is not this file's
//!   call — so the port answers the same shape, `{"error": "date_from must be a date:
//!   next week"}`, one round trip earlier. Same outcome, different words: this is the
//!   one place the error text is the port's and not v1's.
//! - v1 reads every param with `(cast(str, params.get(k)) or "").strip()`
//!   (`:330-334`), and `cast` is a typing cast: a `date_to` of `7` reaches
//!   `_imap_date` as an `int` and `7[:10]` raises `TypeError`, so v1 answers
//!   `{"error": "'int' object is not subscriptable"}` (`:386`). The capability's param
//!   read (`capability.rs`, `param_text`) stringifies what is not a string, and a
//!   non-date string is refused by the bullet above. No non-string param is defined by
//!   v1's card (`capability.py:786-795`), so the case is unreachable from the tool.
//! - The ASCII guard runs per filter in v1's order and stops at the first offender,
//!   while v1 builds the whole criterion list first and encodes it in one pass
//!   (probe S2). Two filters that are both non-ASCII therefore name the same character
//!   here as there — the list order is v1's — but a filter the port refuses never
//!   reaches the ones behind it.
//! - The ingest watermark is the maximum UID of the cycle (probe 25). v1 reaches
//!   the same value through `max()` (`:303`) so the two agree, but the port never
//!   re-derives it from the order of the response.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::agent::params::truthy;
use crate::capabilities::ports::{EmailTriage, ImapSession, SearchCriterion};
use crate::services::locale::utc_now;

use super::imap_wire::{
    FETCH_BODYSTRUCTURE, FETCH_HEADER, FETCH_RFC822, FetchValue, ImapClient, Search, date_epoch,
    imap_date,
};
use super::mime_body::{
    MailError, attachment_meta, extract_attachments, extract_body, parse_headers,
};
use super::triage::INFORMATIONAL;

/// v1 `_INITIAL_DAYS` (`imap_handler.py:48`): the ingest and no-filter listing
/// window, in days.
const INITIAL_DAYS: i64 = 7;

/// v1 `_SEARCH_LIMIT` (`:54`), re-exported so the newest-`limit` rule at `:361`
/// can be stated next to the wire cap that clamps it.
const SEARCH_LIMIT: usize = super::imap_wire::SEARCH_LIMIT;

/// v1 `_SPAM_NAMES` (`:64`).
const SPAM_NAMES: [&str; 5] = ["junk", "spam", "[gmail]/spam", "bulk mail", "spamverdacht"];

/// v1 `_DRAFTS_NAMES` (`:65`).
const DRAFTS_NAMES: [&str; 4] = ["drafts", "[gmail]/drafts", "draft", "entwürfe"];

/// The node texts `_bodystructure_has_attachments` (`:121-138`) looks for; probe
/// 13. Case-folded, because v1 folds every node before comparing.
const ATTACHMENT_TOKENS: [&str; 3] = ["attachment", "filename", "name"];

/// v1 `imap_handler.py:61` — the mailbox every read path selects.
const INBOX: &str = "INBOX";

/// v1's append flags at `:468`, as the wire wants them.
const DRAFT_FLAGS: [&str; 2] = ["\\Draft", "\\Seen"];

/// v1 `services/tmp_storage.py:33-34`: the resolved OS temp directory plus the
/// `chalie_` prefix that marks a path as Chalie-owned and sweepable.
const TMP_PREFIX: &str = "chalie_";

/// A day in seconds, for the 7-day window of probe 1. v1 spells it
/// `timedelta(days=_INITIAL_DAYS)` (`:289`, `:356`).
const SECONDS_PER_DAY: i64 = 86_400;

/// v1 `imap_handler.py:558` — returned, not raised, when the server has no junk
/// mailbox to move to.
const NO_SPAM_FOLDER: &str = "No spam/junk folder found on this mail server";

// ---------------------------------------------------------------------------
// The guards and the leaf helpers v1 shares between its handlers
// ---------------------------------------------------------------------------

/// Which UID guard a handler applies, because v1's two guards are not the same
/// guard (probe 7): `read_email` and `download_attachments` test truthiness
/// (`:394`, `:430`) while `manage_email` tests `is None` only (`:531`). They
/// disagree about exactly one input, the empty string.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Guard {
    /// v1 `if not uid` — the falsy test of `:394` and `:430`.
    Falsy,
    /// v1 `if uid is None` — the identity test of `:531`.
    Absent,
}

/// Which UID guard stopped, because v1's two guards are not the same guard
/// (probe 7): `read_email` and `download_attachments` test truthiness (`:394`,
/// `:430`) while `manage_email` tests `is None` only (`:531`).
enum Uid {
    /// The value `int(uid)` would have produced.
    Resolved(i64),
    /// v1's `"uid is required"` (`:394`, `:430`, `:531`).
    Missing,
    /// v1 replaces whatever CPython's `int()` said with its own text (`:398`,
    /// `:434`, `:535`); probe 8 records where the Rust parse disagrees.
    NotAnInteger,
}

/// v1's `params.get("uid")` followed by `int(...)`. Through the frozen seam a UID
/// arrives as `&str`, so the empty string is the only falsy value Python could
/// have seen and `"0"` survives to the command, exactly as it does at `:394`.
///
/// The parse trims: CPython accepts `" 42 "` and `"+42"` and so does this, while
/// `"4_2"` and non-ASCII digits — which CPython accepts — are reported as not
/// integers here (probe 8).
fn uid_of(raw: &str, guard: Guard) -> Uid {
    if raw.is_empty() && guard == Guard::Falsy {
        return Uid::Missing;
    }
    match raw.trim().parse::<i64>() {
        Ok(uid) => Uid::Resolved(uid),
        Err(_) => Uid::NotAnInteger,
    }
}

impl Uid {
    /// The value on success, or the value v1 returns for the guard that stopped:
    /// `uid is required` (`:394`, `:430`, `:531`) and `uid must be an integer`
    /// (`:398`, `:434`, `:535`), which are v1's own words and not the parser's.
    fn resolve(self) -> Result<i64, Value> {
        match self {
            Self::Resolved(uid) => Ok(uid),
            Self::Missing => Err(error_value("uid is required")),
            Self::NotAnInteger => Err(error_value("uid must be an integer")),
        }
    }
}

/// v1's `{"error": str(exc)}` — the shape every handler falls back to
/// (`:424-426`, `:449-451`, `:471`, `:569`). The seam has no `Result`, which is
/// why the mapping of [`MailError`]'s `Display` into this key lives at this layer
/// and not in `mime_body` or `imap_wire`.
/// How CPython names one character in a `UnicodeEncodeError`: `\xe9` below U+0100,
/// `\u65e5` below U+10000, `\U0001f600` above (probes 2, 3 and 5 — the width follows the
/// code point, not the value).
fn escape(ch: char) -> String {
    let code = u32::from(ch);
    match code {
        0..=0xFF => format!("\\x{code:02x}"),
        0x100..=0xFFFF => format!("\\u{code:04x}"),
        _ => format!("\\U{code:08x}"),
    }
}

/// v1's `if triage_filter and item["triage"] != triage_filter: continue` (`:370-371`).
/// An absent `triage` key can only mean the row was never classified, and v1 reads
/// `item["triage"]` unguarded there, so a row without one drops out.
fn email_is_wanted(email: &Map<String, Value>, wanted: Option<&str>) -> bool {
    match wanted {
        None => true,
        Some(label) => email
            .get("triage")
            .and_then(Value::as_str)
            .is_some_and(|triage| triage == label),
    }
}

fn error_value<S: Into<String>>(reason: S) -> Value {
    let mut out = Map::new();
    out.insert("error".to_string(), Value::String(reason.into()));
    Value::Object(out)
}

/// v1's `item.get(key, "")` over a parsed header dict (`:373-378`, `:416-421`).
/// `parse_headers` always writes the key, so the default is v1's belt-and-braces
/// rather than a case the port expects to reach.
fn text(item: &Value, key: &str) -> Value {
    item.get(key)
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()))
}

/// The fields of a parsed header dict as [`EmailTriage`] wants them. v1 passes
/// the same dict to `classify_email` (`:368`); the option only exists because
/// `parse_headers` answers a [`Value`].
fn fields(item: &Value) -> Map<String, Value> {
    item.as_object().cloned().unwrap_or_default()
}

/// v1 `_find_folder` (`:67-73`): the first folder the server listed whose own name,
/// lower-cased, is one of `names`. The candidate set is never folded and matching
/// is whole-name equality, both pinned by probe 3 and probe 4; the name comes back
/// verbatim because v1 quotes that exact string into `UID MOVE` at `:561`.
fn find_folder(client: &mut dyn ImapClient, names: &[&str]) -> Result<Option<String>, MailError> {
    Ok(client
        .list_folders()?
        .into_iter()
        .find(|folder| {
            let name = folder.name.to_lowercase();
            names.contains(&name.as_str())
        })
        .map(|folder| folder.name))
}

/// v1 `_find_spam_folder` (`:75-76`).
fn find_spam_folder(client: &mut dyn ImapClient) -> Result<Option<String>, MailError> {
    find_folder(client, &SPAM_NAMES)
}

/// v1 `_find_drafts_folder` (`:79-80`).
fn find_drafts_folder(client: &mut dyn ImapClient) -> Result<Option<String>, MailError> {
    find_folder(client, &DRAFTS_NAMES)
}

/// The nodes of a rendered `BODYSTRUCTURE` group, in the order they appear and at
/// any depth: every atom and every quoted string with its escapes undone. Parens
/// are the tuples v1's `_walk` recurses into, and `NIL` and numbers are not
/// emitted because no node v1 tests can be one (`imap_handler.py:125-133`,
/// probe 13, probe 14).
fn nodes(group: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = group.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut word = String::new();
            while let Some(inner) = chars.next() {
                match inner {
                    '\\' => match chars.next() {
                        Some(escaped) => word.push(escaped),
                        None => break,
                    },
                    '"' => break,
                    other => word.push(other),
                }
            }
            out.push(word);
        } else if !(ch.is_whitespace() || ch == '(' || ch == ')') {
            let mut word = ch.to_string();
            while let Some(next) = chars.peek() {
                if next.is_whitespace() || *next == '(' || *next == ')' || *next == '"' {
                    break;
                }
                word.push(*next);
                chars.next();
            }
            out.push(word);
        }
    }
    out
}

/// v1 `_bodystructure_has_attachments` (`:121-138`), over what the wire layer
/// actually hands back: a `BODYSTRUCTURE` FETCH item arrives as one rendered group
/// with its nesting intact and its quoted members still quoted (`imap_wire.rs:1231-1237`,
/// `group_at` at `:1238`; probe 14). v1's walk returns True for any node at any depth whose whole
/// lower-cased text is one of [`ATTACHMENT_TOKENS`], so scanning every node flat
/// is the same decision — and, as in v1, it can never fail: no item, or an item
/// that is not a group, is simply "no attachments".
fn bodystructure_has_attachments(item: Option<&FetchValue>) -> bool {
    let Some(value) = item else {
        return false;
    };
    nodes(&value.as_text())
        .iter()
        .any(|node| ATTACHMENT_TOKENS.contains(&node.to_lowercase().as_str()))
}

/// v1 `new_tmp_path(f"email_{uid}_{uuid4().hex[:8]}")` (`:443`) with
/// `services/tmp_storage.py:31-41`: the resolved OS temp directory, the `chalie_`
/// prefix, then the suffix joined onto it. `tempfile.gettempdir()` is resolved with
/// `os.path.realpath` at import (probe 19), so `std::env::temp_dir()` is canonicalised
/// for the same reason — on macOS the two differ by the `/private` symlink.
///
/// The eight hex digits are not a UUID: this crate declares no RNG, so the suffix is
/// the clock, a process counter and the pid through SHA-256, the same stand-in
/// `imap_wire.rs:842-864` records for v1's `random.randint` (probe 20). Its only job
/// is that two downloads of one UID do not share a directory.
fn attachment_dir(uid: i64) -> PathBuf {
    use sha2::Digest as _;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nonce = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let mut hasher = sha2::Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(nonce.to_le_bytes());
    hasher.update(uid.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = hasher.finalize();
    let suffix: String = digest[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let temp = std::env::temp_dir();
    let root = temp.canonicalize().unwrap_or(temp);
    root.join(format!("{TMP_PREFIX}email_{uid}_{suffix}"))
}

// ---------------------------------------------------------------------------
// The collaborators v1 reaches through module imports
// ---------------------------------------------------------------------------

/// The message a draft appends. `build_outgoing_message` (`:234-262`) — the
/// builder, its attachment reads and its `guess_type` sniff at `:255` — belongs
/// to the MailTransport lane, so the draft path asks for the bytes rather than
/// rebuilding a MIME writer here.
pub trait OutgoingMessage: Send + Sync {
    /// v1 `build_outgoing_message(from_addr, params)` (`:234`) restricted to the
    /// keys the draft path keeps (`:458-464`): `to`, `subject` and `body`, each
    /// already stripped. What comes back goes to `APPEND` verbatim, as
    /// `msg.as_bytes()` does at `:468`.
    fn compose(
        &self,
        from_addr: &str,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<Vec<u8>, MailError>;
}

/// One `manage_email` operation (`:540-565`). v1 picks it with an `operation ==`
/// chain; here the operations are types in a registry, so a fifth operation is a
/// type plus one line of [`default_actions`], and the rejection text at `:537`
/// is rendered from the registry instead of being written twice.
pub trait MailAction: Send + Sync {
    /// The name v1 matches on (`:540`) and echoes back (`:546`, `:550`, `:554`,
    /// `:566`).
    fn name(&self) -> &'static str;

    /// The half every operation shares — `select_folder("INBOX")` read-write
    /// (`:543`, `:548`, `:552`, `:556`; probe 17). It runs before `run` whatever
    /// the operation is, so no operation can forget the SELECT.
    fn select(&self, client: &mut dyn ImapClient) -> Result<(), MailError> {
        client.select_folder(INBOX, false).map(|_| ())
    }

    /// The operation's own commands.
    fn run(
        &self,
        client: &mut dyn ImapClient,
        uid: i64,
        folder: Option<&str>,
    ) -> Result<(), ActionFailure>;
}

impl From<MailError> for ActionFailure {
    fn from(error: MailError) -> Self {
        Self::Protocol(error)
    }
}

/// Why an operation stopped. v1 has two channels and they are not the same: a
/// missing mailbox is a returned `{"error": ...}` (`:558`) while a failed command
/// is an exception the handler turns into the same shape (`:567-569`). Both reach
/// the caller as that one shape, and the seam's `{"error": ...}` is v1's text in
/// either case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionFailure {
    /// Rejected before the command, in v1's own words.
    Refused(String),
    /// A command that failed; [`MailError`]'s `Display` is what v1's `str(exc)`
    /// puts in the same key.
    Protocol(MailError),
}

/// v1's `operation == "delete"` branch (`:542-546`): `UID STORE +FLAGS (\Deleted)`
/// then `UID EXPUNGE <id>` (wire probe 13).
pub struct DeleteMail;

impl MailAction for DeleteMail {
    fn name(&self) -> &'static str {
        "delete"
    }

    fn run(
        &self,
        client: &mut dyn ImapClient,
        uid: i64,
        _folder: Option<&str>,
    ) -> Result<(), ActionFailure> {
        client.delete_messages(&[uid])?;
        client.expunge(&[uid])?;
        Ok(())
    }
}

/// v1's `mark_read` branch (`:547-551`): `set_flags([uid], [b"\\Seen"])`, which is
/// `UID STORE <id> FLAGS (\Seen)` — replace, not add (wire probe 13).
pub struct MarkRead;

impl MailAction for MarkRead {
    fn name(&self) -> &'static str {
        "mark_read"
    }

    fn run(
        &self,
        client: &mut dyn ImapClient,
        uid: i64,
        _folder: Option<&str>,
    ) -> Result<(), ActionFailure> {
        client.set_flags(&[uid], &["\\Seen"])?;
        Ok(())
    }
}

/// v1's `mark_important` branch (`:552-555`).
pub struct MarkImportant;

impl MailAction for MarkImportant {
    fn name(&self) -> &'static str {
        "mark_important"
    }

    fn run(
        &self,
        client: &mut dyn ImapClient,
        uid: i64,
        _folder: Option<&str>,
    ) -> Result<(), ActionFailure> {
        client.set_flags(&[uid], &["\\Flagged"])?;
        Ok(())
    }
}

/// v1's `move_to_spam` branch (`:556-566`).
pub struct MoveToSpam;

impl MailAction for MoveToSpam {
    fn name(&self) -> &'static str {
        "move_to_spam"
    }

    fn run(
        &self,
        client: &mut dyn ImapClient,
        uid: i64,
        folder: Option<&str>,
    ) -> Result<(), ActionFailure> {
        // Divergence: the seam's `folder` has no v1 counterpart — v1 always
        // resolves the junk mailbox itself with `_find_spam_folder` (`:557`).
        let destination = match folder {
            Some(folder) => folder.to_string(),
            None => find_spam_folder(client)?
                .ok_or_else(|| ActionFailure::Refused(NO_SPAM_FOLDER.to_string()))?,
        };
        // Divergence: v1 wraps the MOVE in a bare `except` and falls back to copy +
        // delete + expunge (`:560-565`); the wire layer runs that fallback inside
        // [`ImapClient::move_messages`] behind its own `MOVE` capability probe
        // (wire probe 14), so a MOVE that fails for another reason no longer
        // retries here.
        client.move_messages(&[uid], &destination)?;
        Ok(())
    }
}

/// v1's four operations (`:536`) as a registry of trait objects, so a fifth
/// operation is a type plus one line here, and the rejection sentence at `:537` is
/// rendered from the registry instead of being written twice (probe 16).
#[must_use]
pub fn default_actions() -> Vec<Arc<dyn MailAction>> {
    vec![
        Arc::new(DeleteMail),
        Arc::new(MarkRead),
        Arc::new(MarkImportant),
        Arc::new(MoveToSpam),
    ]
}

// ---------------------------------------------------------------------------
// The session: one live client, held for the length of one seam method
// ---------------------------------------------------------------------------

/// v1's `ImapHandler` (`imap_handler.py:265`) as the [`ImapSession`] seam. v1 is
/// a stateless object the capability hands a fresh client to per call
/// (`capability.py:498` `_run_imap`), and the seam keeps that: one client, one
/// command sequence per method, nothing cached between them.
///
/// The client sits in a [`Mutex`] because the seam's methods take `&self` while
/// [`ImapClient`]'s take `&mut self`. A poisoned guard is taken anyway: only this
/// module holds the client, so a panic elsewhere cannot have left the IMAP
/// conversation in a state the port needs to reason about, and losing a session
/// over a lock is a worse failure than one more command on the socket.
pub struct ImapHandler {
    client: Mutex<Box<dyn ImapClient>>,
    triage: Arc<dyn EmailTriage>,
    actions: Vec<Arc<dyn MailAction>>,
    outgoing: Arc<dyn OutgoingMessage>,
}

impl ImapHandler {
    /// The four collaborators v1 reaches by import or by argument:
    /// `capability.py:469` opens the client, `email_triage.py:58` classifies, the
    /// `MailTransport` lane composes a draft (`:234`) and `:536` names the four
    /// manage operations.
    #[must_use]
    pub fn new(
        client: Box<dyn ImapClient>,
        triage: Arc<dyn EmailTriage>,
        outgoing: Arc<dyn OutgoingMessage>,
    ) -> Self {
        Self {
            client: Mutex::new(client),
            triage,
            actions: default_actions(),
            outgoing,
        }
    }

    /// The client for the length of one method. See the type's note on poisoning.
    fn client(&self) -> MutexGuard<'_, Box<dyn ImapClient>> {
        self.client
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// v1 `read_email` (`:392-424`): read-only `INBOX`, one `UID FETCH <uid>
    /// RFC822`, the headers re-read out of the whole message (`:405`, probe 22),
    /// then the body and, only if there are any, the attachment list. The
    /// seam's `full` flag picks nothing: v1's read path has one shape and it is
    /// the whole message (`:402`), never `RFC822.HEADER`.
    fn read_email(&self, uid: &str) -> Result<Value, MailError> {
        let uid = match uid_of(uid, Guard::Falsy).resolve() {
            Ok(uid) => uid,
            Err(refusal) => return Ok(refusal),
        };
        let mut client = self.client();
        client.select_folder(INBOX, true)?;
        let raw = client.fetch(&[uid], &[FETCH_RFC822])?;
        // A FETCH map is keyed by UID and ascending, so one UID is one entry;
        // v1 tests membership (`if uid not in raw`, `:403`) rather than taking
        // the first entry, and that is what `get` is here.
        let Some(found) = raw.get(&uid) else {
            return Ok(error_value(format!("Email UID {uid} not found")));
        };
        let bytes = found.item(FETCH_RFC822).unwrap_or_default();
        let headers = parse_headers(uid, bytes);
        let mut out = Map::new();
        out.insert("uid".to_string(), Value::from(uid));
        for key in ["message_id", "subject", "from_name", "from_addr", "date"] {
            out.insert(key.to_string(), text(&headers, key));
        }
        out.insert("body".to_string(), Value::String(extract_body(bytes)?));
        // v1 adds the key only when the list is non-empty (`:416-418`), so a
        // message with nothing on it has no `attachments` key at all.
        let attachments = attachment_meta(bytes);
        if !attachments.is_empty() {
            out.insert("attachments".to_string(), Value::Array(attachments));
        }
        Ok(Value::Object(out))
    }

    /// v1 `download_attachments` (`:428-451`): the same FETCH as [`Self::read_email`],
    /// then the parts written into a fresh directory and `{files, uid, count}`.
    fn download_attachments(&self, uid: &str, dir: Option<&str>) -> Result<Value, MailError> {
        let uid = match uid_of(uid, Guard::Falsy).resolve() {
            Ok(uid) => uid,
            Err(refusal) => return Ok(refusal),
        };
        let mut client = self.client();
        client.select_folder(INBOX, true)?;
        let raw = client.fetch(&[uid], &[FETCH_RFC822])?;
        let Some(found) = raw.get(&uid) else {
            return Ok(error_value(format!("Email UID {uid} not found")));
        };
        let bytes = found.item(FETCH_RFC822).unwrap_or_default();
        // Divergence: the seam can name a directory and v1 never could — `:443`
        // always builds `email_<uid>_<hex8>` under the resolved temp root. When no
        // directory is named the v1 path is what is built; when one is, it is
        // created the way v1's `os.makedirs(exist_ok=True)` creates its own.
        let dir = dir.map_or_else(|| attachment_dir(uid), PathBuf::from);
        std::fs::create_dir_all(&dir)?;
        let files = extract_attachments(bytes, &dir)?;
        let count = i64::try_from(files.len()).unwrap_or(i64::MAX);
        let mut out = Map::new();
        out.insert("files".to_string(), Value::Array(files));
        out.insert("uid".to_string(), Value::from(uid));
        out.insert("count".to_string(), Value::from(count));
        Ok(Value::Object(out))
    }

    /// v1 `draft_email` (`:457-472`): the three fields are each stripped and all
    /// three are required, the drafts mailbox is resolved by name, and the
    /// composed message is APPENDed with v1's two flags. Composing the message is
    /// the `MailTransport` lane's [`OutgoingMessage`]; everything else here is
    /// the v1 handler's own choreography.
    fn draft_email(&self, to: &str, subject: &str, body: &str) -> Result<Value, MailError> {
        let (to, subject, body) = (to.trim(), subject.trim(), body.trim());
        if to.is_empty() || subject.is_empty() || body.is_empty() {
            return Ok(error_value("to, subject, and body are required"));
        }
        // v1 composes before it resolves the mailbox (`:465-466`), so a builder
        // failure is reported before the absence of a Drafts folder is.
        let message = self.outgoing.compose("", to, subject, body)?;
        let drafts = {
            let mut client = self.client();
            find_drafts_folder(client.as_mut())?
        };
        let Some(drafts) = drafts else {
            return Ok(error_value("No drafts folder found on this mail server"));
        };
        self.client().append(&drafts, &message, &DRAFT_FLAGS)?;
        let mut out = Map::new();
        out.insert("success".to_string(), Value::Bool(true));
        out.insert("to".to_string(), Value::String(to.to_string()));
        out.insert("subject".to_string(), Value::String(subject.to_string()));
        out.insert("folder".to_string(), Value::String(drafts));
        Ok(Value::Object(out))
    }

    /// v1 `manage_email` (`:529-569`). The operation is looked up in the registry
    /// rather than matched on its name, and the shared read-write `SELECT INBOX`
    /// runs through [`MailAction::select`] so no operation can skip it.
    fn manage_email(
        &self,
        action: &str,
        uid: &str,
        folder: Option<&str>,
    ) -> Result<Value, MailError> {
        // v1's guard here is the `is None` test (`:531`), not the falsy one the
        // other two handlers use, so `"0"` and `" 42 "` are UIDs here.
        let uid = match uid_of(uid, Guard::Absent).resolve() {
            Ok(uid) => uid,
            Err(refusal) => return Ok(refusal),
        };
        let Some(action) = self
            .actions
            .iter()
            .find(|candidate| candidate.name() == action)
        else {
            // v1's rejection sentence lists the operations (`:537`); here the list
            // comes from the registry, so a fifth operation appears in it for free
            // (probe 16). Sorted, because v1 renders `sorted(_valid_ops)`.
            let mut names: Vec<&str> = self.actions.iter().map(|action| action.name()).collect();
            names.sort_unstable();
            return Ok(error_value(format!(
                "operation must be one of: {}",
                names.join(", ")
            )));
        };
        let mut client = self.client();
        // The half every operation shares runs first, through the trait's own
        // `select`, so no operation can forget the read-write SELECT (probe 17).
        let outcome = match action.select(client.as_mut()) {
            Ok(()) => action
                .run(client.as_mut(), uid, folder)
                .map_err(|failure| match failure {
                    ActionFailure::Protocol(error) => error,
                    ActionFailure::Refused(reason) => MailError::Io(reason),
                }),
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => {
                let mut out = Map::new();
                out.insert("success".to_string(), Value::Bool(true));
                out.insert("uid".to_string(), Value::from(uid));
                out.insert(
                    "operation".to_string(),
                    Value::String(action.name().to_string()),
                );
                Ok(Value::Object(out))
            }
            Err(error) => Ok(error_value(error.to_string())),
        }
    }

    /// v1's `utc_now() - timedelta(days=_INITIAL_DAYS)` (`:289`, `:356`) as the
    /// epoch seconds [`Search::Since`] wants. The wire renders the criterion into
    /// `SINCE dd-Mmm-yyyy` itself (`imap_wire.rs:357-362`), and that rendering is
    /// probe S3's truncation: the hour, minute and second v1's `utc_now()` carries
    /// are dropped on the way out, so the window really begins at 00:00:00 UTC of
    /// the day seven days back.
    fn window() -> i64 {
        utc_now()
            .as_second()
            .saturating_sub(INITIAL_DAYS * SECONDS_PER_DAY)
    }

    /// v1's criterion list and the fallback that follows it (`:328-359`): every filter
    /// as the criterion v1 appends for it, in v1's own order, and when no filter was
    /// present at all, the seven-day `SINCE` window (`:356-358`). The `bool` is v1's
    /// `if not criteria:` at `:356`: it decides whether the echo gains a `date_from`
    /// the caller never typed, the only value in that dict this layer invents (`:359`).
    ///
    /// A filter that is present but cannot be carried is an error, not a dropped
    /// filter. v1 hands the server `_imap_date`'s output and a non-date there is a
    /// `BAD` reply, so the caller gets `{"error": ...}` from v1 and gets one from here
    /// too; searching without the filter the caller asked for is the one answer that
    /// would be wrong in both directions.
    fn criteria(list: &[SearchCriterion], window: i64) -> Result<(Vec<Search>, bool), MailError> {
        let mut wire = Vec::new();
        for criterion in list {
            if let Some(shape) = Self::wire_of(criterion)? {
                wire.push(shape);
            }
        }
        // v1 tests the list it just built, so a `triage` filter — which is never
        // appended there (`:353-355`) — does not by itself keep the window away.
        let fell_back = wire.is_empty();
        if fell_back {
            wire.push(Search::Since(window));
        }
        Ok((wire, fell_back))
    }

    /// One filter as the criterion v1 appends for it (`:335-352`), or `None` where
    /// v1's `if` would not have fired. The order of the arms is v1's order, and each
    /// value passes the ASCII guard IMAPClient puts on every SEARCH token before the
    /// command goes out (`imapclient.py:1875,1899`, probes S2 and S3).
    fn wire_of(criterion: &SearchCriterion) -> Result<Option<Search>, MailError> {
        if !criterion.is_criterion() {
            return Ok(None);
        }
        let shape = match criterion {
            SearchCriterion::Sender(sender) => {
                let sender = sender.trim();
                Self::ascii(sender)?;
                Search::From(sender.to_string())
            }
            SearchCriterion::Subject(subject) => {
                let subject = subject.trim();
                Self::ascii(subject)?;
                Search::Subject(subject.to_string())
            }
            SearchCriterion::Keyword(keyword) => {
                let keyword = keyword.trim();
                Self::ascii(keyword)?;
                Search::Text(keyword.to_string())
            }
            SearchCriterion::DateFrom(value) => Search::Since(Self::date_bound(value, criterion)?),
            SearchCriterion::DateTo(value) => Search::Before(Self::date_bound(value, criterion)?),
            SearchCriterion::Unanswered => Search::Unanswered,
            SearchCriterion::Triage(_) => return Ok(None),
        };
        Ok(Some(shape))
    }

    /// A date filter as the epoch seconds the wire's date arms carry. v1 renders it
    /// with `_imap_date` (`:83-88`) and puts that token after `SINCE` or `BEFORE`
    /// (`:345`, `:348`); [`date_epoch`] reads the same two arms, so `2026-12-01`,
    /// `2026-12-01T09:30:00Z` and `01-Dec-2026` all become the `01-Dec-2026` v1 sends
    /// and anything else is refused here rather than by a server (probes S1, S4).
    fn date_bound(value: &str, criterion: &SearchCriterion) -> Result<i64, MailError> {
        let rendered = Self::date_text(value);
        Self::ascii(&rendered)?;
        date_epoch(&rendered)
            .ok_or_else(|| MailError::Io(format!("{} must be a date: {value}", criterion.key(),)))
    }

    /// v1's `_imap_date` (`:83-88`), both arms: a value whose first ten characters
    /// parse as a date is re-rendered `%d-%b-%Y`, and anything else is handed back
    /// untouched for the server to reject — `_imap_date("nope")` is `"nope"` and
    /// `_imap_date("01-Dec-2026")` is `"01-Dec-2026"` (probes S1, S4).
    fn date_text(value: &str) -> String {
        match date_epoch(value) {
            Some(moment) => imap_date(moment),
            None => value.to_string(),
        }
    }

    /// IMAPClient encodes every SEARCH token as us-ascii before it sends a line
    /// (`imapclient.py:1875`, probe S2), so a non-ASCII filter is a
    /// `UnicodeEncodeError` that never reaches a server, which v1's `except` turns
    /// into `{"error": ...}` at `imap_handler.py:386`. The text is reproduced token
    /// for token rather than mangled into UTF-8: a single character names it, a run
    /// names the range, and both are the character index within the item being
    /// encoded, not within the line (probe S3).
    fn ascii(value: &str) -> Result<(), MailError> {
        let chars: Vec<char> = value.chars().collect();
        let Some(first) = chars.iter().position(|ch| !ch.is_ascii()) else {
            return Ok(());
        };
        let mut last = first;
        while last + 1 < chars.len() && !chars[last + 1].is_ascii() {
            last += 1;
        }
        let span = if first == last {
            format!("character '{}' in position {first}", escape(chars[first]))
        } else {
            format!("characters in position {first}-{last}")
        };
        Err(MailError::Io(format!(
            "'ascii' codec can't encode {span}: ordinal not in range(128)"
        )))
    }

    /// v1's `query` echo (`:337`, `:340`, `:343`, `:346`, `:349`, `:352`, `:355`) in
    /// the order v1 writes it: one key per filter that survived, under v1's param
    /// name, holding the value **as the caller wrote it** — which is why the dates are
    /// not the `%d-%b-%Y` string beside them on the wire (`:346`) — `unanswered` as a
    /// bare `True` (`:352`) and `triage` lower-cased (`:355`).
    fn echo_of(list: &[SearchCriterion], window: i64, fell_back: bool) -> Map<String, Value> {
        let mut echo = Map::new();
        for criterion in list {
            match criterion {
                SearchCriterion::Unanswered if criterion.is_criterion() => {
                    echo.insert(criterion.key().to_string(), Value::Bool(true));
                }
                SearchCriterion::Sender(value)
                | SearchCriterion::Subject(value)
                | SearchCriterion::Keyword(value)
                | SearchCriterion::DateFrom(value)
                | SearchCriterion::DateTo(value)
                    if criterion.is_criterion() =>
                {
                    echo.insert(
                        criterion.key().to_string(),
                        Value::String(value.trim().to_string()),
                    );
                }
                // v1 lower-cases `triage` and never strips it (`:353`), so a
                // whitespace-only filter is still a filter it both echoes and obeys.
                SearchCriterion::Triage(value) if !value.is_empty() => {
                    echo.insert(
                        criterion.key().to_string(),
                        Value::String(value.to_lowercase()),
                    );
                }
                _ => {}
            }
        }
        if fell_back {
            echo.insert(
                "date_from".to_string(),
                Value::String(Self::date_from(window)),
            );
        }
        echo
    }

    /// v1's `triage_filter` (`:353`), the filter that never reaches the server and
    /// drops rows the handler already fetched (`:370-371`).
    fn row_filter(list: &[SearchCriterion]) -> Option<String> {
        list.iter().find_map(|criterion| match criterion {
            SearchCriterion::Triage(value) if !value.is_empty() => Some(value.to_lowercase()),
            _ => None,
        })
    }

    /// v1's `date_from` echo (`:358`): the start of that same window as
    /// `%Y-%m-%d`, not the criterion string the server sees.
    fn date_from(window: i64) -> String {
        Timestamp::from_second(window)
            .map(|moment| format!("{}", moment.strftime("%Y-%m-%d")))
            .unwrap_or_default()
    }

    /// v1 `uids[-_SEARCH_LIMIT:] if len(uids) > _SEARCH_LIMIT else uids` (`:361`):
    /// the newest `limit` ids, taken off the **end** of the list the wire returns
    /// in full (`imap_wire.rs:481-488`). A head slice drops current mail, and the
    /// ingest watermark (`:299-306`) then never moves; that is the defect the wire
    /// layer had and lost, replayed one layer up.
    fn newest(ids: Vec<i64>, limit: usize) -> Vec<i64> {
        let skipped = ids.len().saturating_sub(limit);
        ids[skipped..].to_vec()
    }

    /// v1's `classify_email(item)` (`:368`, `email_triage.py:58-74`) through the
    /// [`EmailTriage`] seam, with the seam's own arm: a `None` answer means the
    /// embedding model is unavailable, and v1 has no such case — there the failure
    /// escapes and the whole listing becomes `{"error": ...}`. The port keeps the
    /// listing and answers v1's initial `best_cat`, `informational`
    /// (`email_triage.py:66`), probe 24.
    fn triage_of(item: &Value, triage: &dyn EmailTriage) -> String {
        triage
            .classify(&fields(item))
            .unwrap_or_else(|| INFORMATIONAL.to_string())
    }

    /// v1's listing (`:363-383`): a `RFC822.HEADER` + `BODYSTRUCTURE` FETCH, then
    /// per message the parsed headers, the triage label, the thread fact and the
    /// nine keys v1 returns. The attachment fact comes from `BODYSTRUCTURE` alone
    /// because that is all this path asks the server for (`:364`, probe 12, probe
    /// 22); `attachments_have_content` has no wire shape here.
    ///
    /// v1 walks `sorted(raw.keys(), reverse=True)` (`:366`). The wire keys its
    /// FETCH map by UID and so returns it ascending (`imap_wire.rs:495-501`),
    /// which makes the reversed id list the same order; a UID the server did not
    /// return is skipped, as v1's `raw[u]` would have raised on it.
    fn listing(
        client: &mut dyn ImapClient,
        triage: &dyn EmailTriage,
        ids: &[i64],
        wanted: Option<&str>,
    ) -> Result<Vec<Value>, MailError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let raw = client.fetch(ids, &[FETCH_HEADER, FETCH_BODYSTRUCTURE])?;
        let mut emails = Vec::new();
        for uid in ids.iter().rev() {
            let Some(found) = raw.get(uid) else {
                continue;
            };
            let item = parse_headers(*uid, found.item(FETCH_HEADER).unwrap_or_default());
            let mut email = Map::new();
            email.insert("uid".to_string(), Value::from(*uid));
            for key in ["message_id", "subject", "from_name", "from_addr", "date"] {
                email.insert(key.to_string(), text(&item, key));
            }
            email.insert(
                "triage".to_string(),
                Value::String(Self::triage_of(&item, triage)),
            );
            // v1's thread fact is the presence of `In-Reply-To` (`:369`, probe 23)
            // — the angle-bracketed id, which `parse_headers` never strips.
            let in_reply_to = item.get("in_reply_to").cloned().unwrap_or_default();
            email.insert("is_thread".to_string(), Value::Bool(truthy(&in_reply_to)));
            email.insert(
                "has_attachments".to_string(),
                Value::Bool(bodystructure_has_attachments(
                    found.items.get(FETCH_BODYSTRUCTURE),
                )),
            );
            // v1's post-fetch filter (`:370-371`): the label is decided first, so a
            // row that does not match is dropped *after* it was classified, and the
            // count beside the listing is `len(results)` of what survived (`:383`).
            if email_is_wanted(&email, wanted) {
                emails.push(Value::Object(email));
            }
        }
        Ok(emails)
    }

    /// v1 `search` (`:324-386`): read-only `INBOX` (`:327`, probe 17), the criteria
    /// v1 assembled from the seven filters (`:328-359`), v1's newest-`limit` slice of
    /// the ids the server listed (`:361`), the listing with v1's row filter inside it
    /// (`:370-371`), and the `{emails, count, query}` envelope (`:363`, `:383`).
    ///
    /// Two orders matter and both are v1's. The slice is taken **before** the fetch and
    /// the filter, so a triage category narrows at most ten rows and never more; and
    /// `count` is `len(results)` **after** the filter, so it can come back under the cap
    /// (`:383`) — a count of hits would be a number v1 never returns.
    ///
    /// `limit` can only lower v1's cap, never lift it — `_SEARCH_LIMIT` is not a
    /// parameter in v1 (`:52-53`) — so it is applied as `min(limit, SEARCH_LIMIT)`.
    fn search_email(&self, list: &[SearchCriterion], limit: usize) -> Result<Value, MailError> {
        let window = Self::window();
        let mut client = self.client();
        // v1 opens the mailbox (`:327`) before it builds a single criterion, so a filter
        // this layer refuses is still refused after the `EXAMINE` the server saw.
        client.select_folder(INBOX, true)?;
        let (criteria, fell_back) = Self::criteria(list, window)?;
        let echo = Self::echo_of(list, window, fell_back);
        let wanted = Self::row_filter(list);
        let ids = Self::newest(client.search(&criteria)?, limit.min(SEARCH_LIMIT));
        let emails = Self::listing(
            client.as_mut(),
            self.triage.as_ref(),
            &ids,
            wanted.as_deref(),
        )?;
        let count = i64::try_from(emails.len()).unwrap_or(i64::MAX);
        let mut out = Map::new();
        out.insert("emails".to_string(), Value::Array(emails));
        out.insert("count".to_string(), Value::from(count));
        out.insert("query".to_string(), Value::Object(echo));
        Ok(Value::Object(out))
    }

    /// v1's `wm or None` (`:291`, `:305`): a watermark of 0 is reported as JSON
    /// null, never as 0, which is what tells a caller “nothing has ever been
    /// fetched” apart from “everything up to UID 0”.
    fn watermark(value: i64) -> Value {
        match value {
            0 => Value::Null,
            value => Value::from(value),
        }
    }

    /// v1 `ingest` (`:286-306`): the open UID range above the watermark, or the
    /// 7-day window when there is no watermark (`:290`), one header-only FETCH
    /// (`:293`, no `BODYSTRUCTURE`, probe 22), and only the messages strictly
    /// above the watermark (`:300`). Nothing is capped here: v1's `_SEARCH_LIMIT`
    /// slice belongs to the listing (`:361`) and a capped ingest list is what
    /// freezes a watermark.
    ///
    /// The watermark is the capability's to keep (the seam says so); this answers
    /// with v1's own arithmetic for what it would have written, `max_uid if
    /// max_uid > wm else wm or None` (`:305`). v1 swallows every failure here and
    /// answers `(items, wm or None)` (`:307-309`); the seam has one [`Value`] to
    /// answer with, so a failure arrives as `{"error": ...}` and the caller cannot
    /// tell “nothing new” from “the socket died”.
    pub fn ingest(&self, watermark: Option<i64>) -> Result<Value, MailError> {
        let last = watermark.unwrap_or(0);
        let criteria = match last {
            0 => vec![Search::Since(Self::window())],
            last => vec![Search::UidRange {
                first: last + 1,
                last: None,
            }],
        };
        let mut out = Map::new();
        let mut client = self.client();
        client.select_folder(INBOX, true)?;
        let ids = client.search(&criteria)?;
        if ids.is_empty() {
            out.insert("emails".to_string(), Value::Array(Vec::new()));
            out.insert("watermark".to_string(), Self::watermark(last));
            return Ok(Value::Object(out));
        }
        let raw = client.fetch(&ids, &[FETCH_HEADER])?;
        let mut emails = Vec::new();
        let mut highest = last;
        for (uid, found) in &raw {
            if *uid <= last {
                continue;
            }
            emails.push(parse_headers(
                *uid,
                found.item(FETCH_HEADER).unwrap_or_default(),
            ));
            highest = highest.max(*uid);
        }
        out.insert("emails".to_string(), Value::Array(emails));
        out.insert(
            "watermark".to_string(),
            if highest > last {
                Value::from(highest)
            } else {
                Self::watermark(last)
            },
        );
        Ok(Value::Object(out))
    }
}

impl ImapSession for ImapHandler {
    fn search(&self, criteria: &[SearchCriterion], limit: usize) -> Value {
        match self.search_email(criteria, limit) {
            Ok(value) => value,
            Err(error) => error_value(error.to_string()),
        }
    }

    fn read(&self, uid: &str, _full: bool) -> Value {
        match self.read_email(uid) {
            Ok(value) => value,
            Err(error) => error_value(error.to_string()),
        }
    }

    fn attachments(&self, uid: &str, dir: Option<&str>) -> Value {
        match self.download_attachments(uid, dir) {
            Ok(value) => value,
            Err(error) => error_value(error.to_string()),
        }
    }

    fn draft(&self, to: &str, subject: &str, body: &str) -> Value {
        match self.draft_email(to, subject, body) {
            Ok(value) => value,
            Err(error) => error_value(error.to_string()),
        }
    }

    fn manage(&self, action: &str, uid: &str, folder: Option<&str>) -> Value {
        match self.manage_email(action, uid, folder) {
            Ok(value) => value,
            Err(error) => error_value(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use crate::capabilities::mail::imap_wire::{FetchResult, Folder, Mailbox};

    /// A scripted [`ImapClient`]: every command it is handed goes into a transcript
    /// the test keeps a handle on, and the answers are the fields below. The
    /// transcript is what lets a test assert on the command v1 would have sent — the
    /// criterion string, the mailbox open mode, the flag list — and not only on the
    /// JSON that came back.
    #[derive(Default)]
    struct Fake {
        folders: Vec<Folder>,
        ids: Vec<i64>,
        headers: BTreeMap<i64, Vec<u8>>,
        structure: BTreeMap<i64, String>,
        message: BTreeMap<i64, Vec<u8>>,
        fail: Option<String>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn record(&self, call: &str) {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(call.to_string());
        }
    }

    impl ImapClient for Fake {
        fn login(&mut self, user: &str, _password: &str) -> Result<(), MailError> {
            self.record(&format!("LOGIN {user}"));
            Ok(())
        }

        fn select_folder(&mut self, folder: &str, readonly: bool) -> Result<Mailbox, MailError> {
            // Wire probe 5: a read-only open is an EXAMINE. That is what decides
            // whether a later STORE is legal at all (probe 17).
            self.record(&format!(
                "{} {folder}",
                if readonly { "EXAMINE" } else { "SELECT" }
            ));
            Ok(Mailbox {
                name: folder.to_string(),
                readonly,
                ..Mailbox::default()
            })
        }

        fn search(&mut self, criteria: &[Search]) -> Result<Vec<i64>, MailError> {
            let line = criteria
                .iter()
                .map(Search::to_imap)
                .collect::<Vec<String>>()
                .join(" ");
            self.record(&format!("SEARCH {line}"));
            match &self.fail {
                Some(reason) => Err(MailError::Io(reason.clone())),
                None => Ok(self.ids.clone()),
            }
        }

        fn fetch(
            &mut self,
            uids: &[i64],
            data: &[&str],
        ) -> Result<BTreeMap<i64, FetchResult>, MailError> {
            self.record(&format!("FETCH {uids:?} {data:?}"));
            if let Some(reason) = &self.fail {
                return Err(MailError::Io(reason.clone()));
            }
            let mut out = BTreeMap::new();
            for uid in uids {
                let mut items = BTreeMap::new();
                if let Some(headers) = self.headers.get(uid) {
                    items.insert(FETCH_HEADER.to_string(), FetchValue::Bytes(headers.clone()));
                }
                if let Some(structure) = self.structure.get(uid) {
                    items.insert(
                        FETCH_BODYSTRUCTURE.to_string(),
                        FetchValue::Atom(structure.clone()),
                    );
                }
                if let Some(message) = self.message.get(uid) {
                    items.insert(FETCH_RFC822.to_string(), FetchValue::Bytes(message.clone()));
                }
                // A UID the server does not answer for: v1's `raw[u]` raised
                // KeyError there, which is the path behind `Email UID n not found`.
                if items.is_empty() {
                    continue;
                }
                out.insert(
                    *uid,
                    FetchResult {
                        seq: 0,
                        uid: Some(*uid),
                        items,
                    },
                );
            }
            Ok(out)
        }

        fn append(&mut self, folder: &str, msg: &[u8], flags: &[&str]) -> Result<(), MailError> {
            self.record(&format!("APPEND {folder} {flags:?} {} bytes", msg.len()));
            Ok(())
        }

        fn delete_messages(&mut self, uids: &[i64]) -> Result<(), MailError> {
            self.record(&format!("DELETE {uids:?}"));
            Ok(())
        }

        fn expunge(&mut self, uids: &[i64]) -> Result<(), MailError> {
            self.record(&format!("EXPUNGE {uids:?}"));
            Ok(())
        }

        fn set_flags(&mut self, uids: &[i64], flags: &[&str]) -> Result<(), MailError> {
            self.record(&format!("FLAGS {uids:?} {flags:?}"));
            Ok(())
        }

        fn move_messages(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError> {
            self.record(&format!("MOVE {uids:?} {folder}"));
            Ok(())
        }

        fn copy(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError> {
            self.record(&format!("COPY {uids:?} {folder}"));
            Ok(())
        }

        fn list_folders(&mut self) -> Result<Vec<Folder>, MailError> {
            self.record("LIST");
            Ok(self.folders.clone())
        }

        fn logout(&mut self) -> Result<(), MailError> {
            self.record("LOGOUT");
            Ok(())
        }
    }

    /// The classifier with one fixed answer. `None` is the seam's arm v1 does not
    /// have: the embedding model is unavailable (probe 24).
    struct FixedTriage(Option<&'static str>);

    impl EmailTriage for FixedTriage {
        fn classify(&self, _item: &Map<String, Value>) -> Option<String> {
            self.0.map(str::to_string)
        }
    }

    /// The builder the `MailTransport` lane owns (`:234-262`), standing in for it
    /// here because composing a message is not this lane to write.
    struct ScriptedMessage;

    impl OutgoingMessage for ScriptedMessage {
        fn compose(
            &self,
            from_addr: &str,
            to: &str,
            subject: &str,
            body: &str,
        ) -> Result<Vec<u8>, MailError> {
            Ok(
                format!("From: {from_addr}\r\nTo: {to}\r\nSubject: {subject}\r\n\r\n{body}\r\n")
                    .into_bytes(),
            )
        }
    }

    fn folder(name: &str) -> Folder {
        Folder {
            flags: Vec::new(),
            delimiter: Some("/".to_string()),
            name: name.to_string(),
        }
    }

    /// A header block as `RFC822.HEADER` delivers it (`:297`, `:367`, probe 22).
    /// The date is a fixed instant so the parsed `date` can be asserted rather
    /// than noticed.
    fn headers_of(subject: &str, in_reply_to: Option<&str>) -> Vec<u8> {
        let mut block = format!(
            "Subject: {subject}\r\nFrom: Alice <alice@example.com>\r\nTo: Bob <bob@example.com>\r\nDate: Tue, 09 Dec 2026 10:00:00 +0000\r\n"
        );
        if let Some(parent) = in_reply_to {
            block.push_str(&format!("In-Reply-To: {parent}\r\n"));
        }
        block.into_bytes()
    }

    /// A whole message with one attachment, as `RFC822` delivers it (`:405`,
    /// `:441`, probe 22).
    fn message_with_attachment() -> Vec<u8> {
        b"Subject: Report\r\nFrom: Alice <alice@example.com>\r\nDate: Tue, 09 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/plain; charset=\"utf-8\"\r\n\r\nBody text\r\n--B\r\nContent-Type: application/pdf; name=\"report.pdf\"\r\nContent-Disposition: attachment; filename=\"report.pdf\"\r\n\r\npdf bytes\r\n--B--\r\n".to_vec()
    }

    /// The header and `BODYSTRUCTURE` answers for a listing of `ids`. The
    /// structure is the text the wire renders a BODYSTRUCTURE group as (probe 14)
    /// and is deliberately attachment-free unless a test says otherwise.
    fn listed(ids: &[i64]) -> (BTreeMap<i64, Vec<u8>>, BTreeMap<i64, String>) {
        let headers = ids
            .iter()
            .map(|uid| (*uid, headers_of(&format!("Subject {uid}"), None)))
            .collect();
        let structure = ids
            .iter()
            .map(|uid| {
                (
                    *uid,
                    format!("(\"text\" (\"plain\") NIL NIL \"7bit\" {uid} 1)"),
                )
            })
            .collect();
        (headers, structure)
    }

    fn session(fake: Fake, label: Option<&'static str>) -> (ImapHandler, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::clone(&fake.calls);
        let handler = ImapHandler::new(
            Box::new(fake),
            Arc::new(FixedTriage(label)),
            Arc::new(ScriptedMessage),
        );
        (handler, calls)
    }

    fn transcript(calls: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn sent(calls: &Arc<Mutex<Vec<String>>>, prefix: &str) -> bool {
        transcript(calls)
            .iter()
            .any(|call| call.starts_with(prefix))
    }

    /// v1 `_find_folder` (`:67-73`): the folder's own name is folded, the
    /// candidates are not (`:70-71`), the test is whole-name equality, and the
    /// first `LIST` hit wins. Probes 3 and 4.
    #[test]
    fn folder_matching_is_whole_name_case_folded_and_first_hit() {
        let mut fake = Fake {
            folders: vec![
                folder("INBOX"),
                folder("Junk/Archive"),
                folder("Junk"),
                folder("[Gmail]/Spam"),
            ],
            ..Fake::default()
        };
        // `junk/archive` is not a member of v1's set: the test is whole-name
        // equality, never a prefix (probe 3), so the first LIST hit is `Junk`.
        assert_eq!(
            find_spam_folder(&mut fake).unwrap_or_default().as_deref(),
            Some("Junk")
        );
        assert_eq!(
            find_folder(&mut fake, &["[gmail]/spam"])
                .unwrap_or_default()
                .as_deref(),
            Some("[Gmail]/Spam")
        );
        // `Junk/Archive` is not a junk name in v1's set (`:64`), and a prefix of a
        // folder name is not a match: the compare is the whole name.
        assert_eq!(find_folder(&mut fake, &["junk/"]).unwrap_or_default(), None);
        assert_eq!(find_drafts_folder(&mut fake).unwrap_or_default(), None);
    }

    /// v1 `_bodystructure_has_attachments` (`:121-138`): any node, at any depth,
    /// whole and case-folded. The nested case is v1's own test
    /// `test_bodystructure_detects_attachments_in_nested_rfc822` (probe 13), and
    /// the `Bytes` case is what the wire actually hands back (probe 14).
    #[test]
    fn bodystructure_is_scanned_at_every_depth() {
        let nested = FetchValue::Atom(
            r#"((("text" ("plain") ("charset" "utf-8") NIL NIL "7bit" 5 1) NIL NIL NIL NIL)
               NIL NIL NIL NIL
               (("image" "png") ("filename" "x.png") NIL NIL "base64" 8 1) NIL NIL NIL NIL
               NIL NIL NIL NIL) 4 NIL NIL NIL"#
                .to_string(),
        );
        assert!(bodystructure_has_attachments(Some(&nested)));
        // The same shape as a literal rather than an atom: the wire renders it as
        // lossy text and the answer must not change.
        let literal = FetchValue::Bytes(
            br#"(("application" "pdf") ("name" "y.pdf") NIL NIL "base64" 9 1) NIL NIL NIL NIL)"#
                .to_vec(),
        );
        assert!(bodystructure_has_attachments(Some(&literal)));
        let plain = FetchValue::Atom(
            r#"("text" ("plain") ("charset" "us-ascii") NIL NIL "7bit" 42 1)"#.to_string(),
        );
        assert!(!bodystructure_has_attachments(Some(&plain)));
        // v1 folds every node before comparing (`:127`).
        let folded = FetchValue::Atom(r#"("TEXT" ("PLAIN") "ATTACHMENT")"#.to_string());
        assert!(bodystructure_has_attachments(Some(&folded)));
        // No item at all is "no attachments", not an error (`:122-123`).
        assert!(!bodystructure_has_attachments(None));
    }

    /// v1 `new_tmp_path(f"email_{uid}_{hex8}")` (`:443`) over
    /// `services/tmp_storage.py:31-41`: the resolved temp root, the `chalie_`
    /// prefix, and a suffix whose only job is that two downloads of one UID do not
    /// collide. Probes 19 and 20.
    #[test]
    fn attachment_dir_is_chalie_owned_and_unique() {
        let first = attachment_dir(7);
        let second = attachment_dir(7);
        assert_ne!(first, second);
        let name = first
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(name.starts_with("chalie_email_7_"));
        let suffix = name[(name.len() - 8)..].to_string();
        assert_eq!(suffix.len(), 8);
        assert!(
            suffix
                .chars()
                .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
        );
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap_or_else(|_| std::env::temp_dir());
        assert_eq!(first.parent(), Some(root.as_path()));
    }

    /// Probes 7 and 8: v1's two guards are different tests and disagree on the
    /// empty string alone, and the port's integer parse is not CPython's.
    #[test]
    fn the_two_uid_guards_disagree_only_on_the_empty_string() {
        assert!(matches!(uid_of("", Guard::Falsy), Uid::Missing));
        assert!(matches!(uid_of("", Guard::Absent), Uid::NotAnInteger));
        for guard in [Guard::Falsy, Guard::Absent] {
            assert!(matches!(uid_of("0", guard), Uid::Resolved(0)));
            assert!(matches!(uid_of(" 42 ", guard), Uid::Resolved(42)));
            assert!(matches!(uid_of("+7", guard), Uid::Resolved(7)));
            // CPython accepts both of these; this parse does not (probe 8).
            assert!(matches!(uid_of("4_2", guard), Uid::NotAnInteger));
            assert!(matches!(uid_of("٤٢", guard), Uid::NotAnInteger));
        }
        let refused = uid_of("", Guard::Falsy).resolve().err();
        let unparsed = uid_of("x", Guard::Falsy).resolve().err();
        assert_eq!(
            refused.unwrap_or_default()["error"].as_str(),
            Some("uid is required")
        );
        assert_eq!(
            unparsed.unwrap_or_default()["error"].as_str(),
            Some("uid must be an integer")
        );
    }

    /// The trap of this lane, pinned twice: the wire returns every UID, and v1's
    /// cap at `:361` is `uids[-_SEARCH_LIMIT:]` — the **tail**. A head slice drops
    /// current mail, and with 25 ids in the mailbox the oldest must never be
    /// fetched.
    #[test]
    fn search_keeps_the_newest_ids_and_never_the_oldest() {
        let ids: Vec<i64> = (1..=25).collect();
        let (headers, structure) = listed(&ids);
        let fake = Fake {
            ids: ids.clone(),
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 10);
        let newest: Vec<i64> = (16..=25).collect();
        assert!(sent(
            &calls,
            &format!("FETCH {newest:?} [\"RFC822.HEADER\", \"BODYSTRUCTURE\"]")
        ));
        assert!(!sent(&calls, "FETCH [1, 2"));
        let emails = out["emails"].as_array().cloned().unwrap_or_default();
        assert_eq!(emails.len(), 10);
        // v1 `sorted(raw.keys(), reverse=True)` (`:366`): newest first.
        assert_eq!(
            emails.first().and_then(|email| email["uid"].as_i64()),
            Some(25)
        );
        assert_eq!(
            emails.last().and_then(|email| email["uid"].as_i64()),
            Some(16)
        );
        assert_eq!(out["count"].as_i64(), Some(10));
        assert_eq!(out["query"]["keyword"].as_str(), Some("invoice"));
        assert!(sent(&calls, "SEARCH TEXT \"invoice\""));
    }

    /// v1 builds the listing dict at `:372-382`; the key set is that literal and
    /// nothing else — no `attachments`, no `to`, no `in_reply_to`.
    #[test]
    fn listing_carries_exactly_v1s_nine_keys() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, _calls) = session(fake, Some("noise"));
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 10);
        let email = out["emails"][0].as_object().cloned().unwrap_or_default();
        let mut keys: Vec<String> = email.keys().cloned().collect();
        keys.sort();
        let mut expected: Vec<String> = [
            "date",
            "from_addr",
            "from_name",
            "has_attachments",
            "is_thread",
            "message_id",
            "subject",
            "triage",
            "uid",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        expected.sort();
        assert_eq!(keys, expected);
        assert_eq!(email["from_addr"].as_str(), Some("alice@example.com"));
        assert_eq!(email["from_name"].as_str(), Some("Alice"));
        assert_eq!(email["triage"].as_str(), Some("noise"));
        assert!(
            email["date"]
                .as_str()
                .unwrap_or_default()
                .starts_with("2026-12-09")
        );
        assert!(!email["has_attachments"].as_bool().unwrap_or(true));
    }

    /// Probe 23: v1's thread fact is `bool(item.get("in_reply_to"))` (`:369`), and
    /// `parse_headers` keeps the angle brackets (`:109-110`). There is no
    /// uid+internaldate fingerprint anywhere in this v1 revision.
    #[test]
    fn is_thread_is_the_presence_of_in_reply_to() {
        let mut headers = BTreeMap::new();
        headers.insert(9, headers_of("Re: Invoice", Some("<parent@example.com>")));
        headers.insert(10, headers_of("Invoice", None));
        let ids: Vec<i64> = vec![9, 10];
        let (_ignored, structure) = listed(&ids);
        let fake = Fake {
            ids,
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, _calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 10);
        let emails = out["emails"].as_array().cloned().unwrap_or_default();
        let thread_of = |uid: i64| {
            emails
                .iter()
                .find(|email| email["uid"].as_i64() == Some(uid))
                .and_then(|email| email["is_thread"].as_bool())
        };
        assert_eq!(thread_of(9), Some(true));
        assert_eq!(thread_of(10), Some(false));
    }

    /// Probe 24: the seam answers `None` when the embedding model is unavailable,
    /// which v1 has no arm for. The listing survives on v1's initial `best_cat`.
    #[test]
    fn an_unavailable_classifier_answers_v1s_default_label() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, _calls) = session(fake, None);
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 10);
        assert_eq!(out["count"].as_i64(), Some(1));
        assert_eq!(out["emails"][0]["triage"].as_str(), Some(INFORMATIONAL));
    }

    /// v1 `:355-358`: with no filter at all the search runs on the 7-day window and
    /// echoes its start as `date_from` — a `%Y-%m-%d`, not the criterion string.
    #[test]
    fn a_windowed_search_echoes_the_window_it_sent() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        // A fixed instant, the same one `services/locale.rs:574` pins: the echo is
        // `%Y-%m-%d` of the window start, not the criterion string the wire sends.
        assert_eq!(ImapHandler::date_from(1_796_896_800), "2026-12-10");
        let out = handler.search(&[], 10);
        assert!(sent(&calls, "SEARCH SINCE "));
        // Probe 1: `dd-Mmm-yyyy` and nothing else on that line — the hour, minute
        // and second v1's `utc_now()` carries are gone before the criterion is.
        let line = transcript(&calls)
            .into_iter()
            .find(|call| call.starts_with("SEARCH SINCE "))
            .unwrap_or_default();
        assert_eq!(line.len(), "SEARCH SINCE 10-Dec-2026".len());
        assert_eq!(out["query"]["date_from"].as_str().map(str::len), Some(10));
        assert_eq!(out["query"].as_object().map(Map::len), Some(1));
    }

    /// v1 `ingest` (`:286-306`) with no watermark: the 7-day `SINCE` window, one
    /// header-only FETCH (probe 22 — no `BODYSTRUCTURE` on this path), and the
    /// watermark v1 would have written.
    #[test]
    fn ingest_opens_the_seven_day_window_and_asks_for_headers_only() {
        let (headers, _structure) = listed(&[3, 5, 8]);
        let fake = Fake {
            ids: vec![3, 5, 8],
            headers,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.ingest(None).unwrap_or_default();
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(3));
        assert_eq!(out["watermark"].as_i64(), Some(8));
        assert!(sent(&calls, "EXAMINE INBOX"));
        assert!(sent(&calls, "SEARCH SINCE "));
        assert!(sent(
            &calls,
            &format!("FETCH [3, 5, 8] [\"{}\"]", FETCH_HEADER)
        ));
    }

    /// v1 `:290`: once there is a watermark the window is an open UID range, not a
    /// date, so a mailbox whose dates are wrong still yields its new mail.
    #[test]
    fn ingest_with_a_watermark_asks_for_the_open_uid_range() {
        let (headers, _structure) = listed(&[8, 9]);
        let fake = Fake {
            ids: vec![8, 9],
            headers,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.ingest(Some(7)).unwrap_or_default();
        assert!(sent(&calls, "SEARCH UID 8:*"));
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(2));
        assert_eq!(out["watermark"].as_i64(), Some(9));
    }

    /// Probe 11: the watermark is arithmetic, not "the newest UID seen". A UID the
    /// server no longer has must not drag the watermark back.
    #[test]
    fn a_watermark_survives_a_message_the_server_no_longer_returns() {
        let fake = Fake {
            ids: vec![8],
            // No header answer for 8: the FETCH map comes back empty for it.
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.ingest(Some(7)).unwrap_or_default();
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(0));
        assert_eq!(out["watermark"].as_i64(), Some(7));
        assert!(sent(&calls, "SEARCH UID 8:*"));
    }

    /// v1's `wm or None` (`:291`, `:305`): a watermark of 0 is JSON null, so
    /// "nothing has ever been fetched" is distinguishable from a real UID.
    #[test]
    fn nothing_ever_fetched_is_reported_as_null() {
        let fake = Fake::default();
        let (handler, _calls) = session(fake, Some("noise"));
        let out = handler.ingest(None).unwrap_or_default();
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(0));
        assert!(out["watermark"].is_null());
    }

    /// The ingest items are `parse_headers`' dict (`:297`) and nothing else: nine
    /// keys including `to`, `in_reply_to` and `has_unsubscribe`, none of which the
    /// listing returns. Probe 21, probe 22.
    #[test]
    fn ingest_items_carry_the_parse_headers_shape() {
        let (headers, _structure) = listed(&[3]);
        let fake = Fake {
            ids: vec![3],
            headers,
            ..Fake::default()
        };
        let (handler, _calls) = session(fake, Some("noise"));
        let out = handler.ingest(None).unwrap_or_default();
        let item = out["emails"][0].as_object().cloned().unwrap_or_default();
        let mut keys: Vec<String> = item.keys().cloned().collect();
        keys.sort();
        let mut expected: Vec<String> = [
            "date",
            "from_addr",
            "from_name",
            "has_unsubscribe",
            "in_reply_to",
            "message_id",
            "subject",
            "to",
            "uid",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        expected.sort();
        assert_eq!(keys, expected);
    }

    /// v1 `ingest:300`: the filter is the UID, not the date, so a message at or
    /// below the watermark is never returned again even if the server listed it.
    #[test]
    fn ingest_never_replays_a_message_at_or_below_the_watermark() {
        let (headers, _structure) = listed(&[7, 8]);
        let fake = Fake {
            ids: vec![7, 8],
            headers,
            ..Fake::default()
        };
        let (handler, _calls) = session(fake, Some("noise"));
        let out = handler.ingest(Some(7)).unwrap_or_default();
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(1));
        assert_eq!(out["watermark"].as_i64(), Some(8));
    }

    /// v1 `search_email` swallows everything into `str(exc)` (`:386-388`) and the
    /// seam has one `Value` to answer with, so a dead socket arrives in the same
    /// key the guards use.
    #[test]
    fn a_command_failure_becomes_v1s_error_key() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            fail: Some("connection reset".to_string()),
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 10);
        assert_eq!(out["error"].as_str(), Some("connection reset"));
        assert_eq!(out.as_object().map(Map::len), Some(1));
        assert!(sent(&calls, "EXAMINE INBOX"));
        // The inherent methods keep the `Result`; only the seam turns the failure
        // into that key, and both carry the same text.
        let failure = handler.ingest(Some(3)).err().map(|error| error.to_string());
        assert_eq!(failure.as_deref(), Some("connection reset"));
        assert_eq!(
            handler.read("4", false)["error"].as_str(),
            Some("connection reset")
        );
    }

    /// v1 `read_email` (`:392-424`): the seven keys plus `body`, and `attachments`
    /// only when there is something to list (`:425-426`, probe 21). The body comes
    /// out of the whole `RFC822` message, whose headers are re-parsed from it
    /// (`:405`, probe 22), and the attachment keys are `attachment_meta`'s own:
    /// `filename`, `size`, `mime`.
    #[test]
    fn read_email_builds_v1s_shape_and_omits_an_empty_attachment_list() {
        let mut message = BTreeMap::new();
        message.insert(7, message_with_attachment());
        let fake = Fake {
            message,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.read("7", false);
        let mut keys: Vec<String> = out
            .as_object()
            .cloned()
            .unwrap_or_default()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        let mut expected: Vec<String> = [
            "attachments",
            "body",
            "date",
            "from_addr",
            "from_name",
            "message_id",
            "subject",
            "uid",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        expected.sort();
        assert_eq!(keys, expected);
        assert_eq!(out["uid"].as_i64(), Some(7));
        assert_eq!(out["subject"].as_str(), Some("Report"));
        assert_eq!(out["body"].as_str(), Some("Body text"));
        let attachments = out["attachments"].as_array().cloned().unwrap_or_default();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0]["filename"].as_str(), Some("report.pdf"));
        assert_eq!(attachments[0]["mime"].as_str(), Some("application/pdf"));
        assert!(sent(&calls, &format!("FETCH [7] [\"{FETCH_RFC822}\"]")));
        assert!(sent(&calls, "EXAMINE INBOX"));
        // The same message with nothing on it carries no `attachments` key at all.
        let mut plain = BTreeMap::new();
        plain.insert(7, b"Subject: Note\r\nFrom: Alice <alice@example.com>\r\nDate: Tue, 09 Dec 2026 10:00:00 +0000\r\n\r\nJust text\r\n".to_vec());
        let (handler, _calls) = session(
            Fake {
                message: plain,
                ..Fake::default()
            },
            Some("noise"),
        );
        let out = handler.read("7", false);
        assert!(out.get("attachments").is_none());
        // v1 reads the payload through `email.policy.default` and `get_content()`
        // (`:151`, `:158`), which on this interpreter keeps the body's CRLF; the
        // port of that rule is `extract_body`, so the trailing pair is expected
        // here rather than a stripped line (probe 28).
        assert_eq!(out["body"].as_str(), Some("Just text\r\n"));
    }

    /// v1 `:394`, `:398` and `:403`: the falsy guard, the integer guard, and
    /// membership of the FETCH map — the UID appears as an integer in that text.
    #[test]
    fn read_reports_a_missing_message_in_v1s_words() {
        let (handler, _calls) = session(Fake::default(), Some("noise"));
        assert_eq!(
            handler.read("", false)["error"].as_str(),
            Some("uid is required")
        );
        assert_eq!(
            handler.read("x", false)["error"].as_str(),
            Some("uid must be an integer")
        );
        assert_eq!(
            handler.read("7", false)["error"].as_str(),
            Some("Email UID 7 not found")
        );
        // v1's guard is `if not uid`, so the string "0" is a UID and reaches the
        // FETCH (probe 7).
        assert_eq!(
            handler.read("0", false)["error"].as_str(),
            Some("Email UID 0 not found")
        );
    }

    /// Probe 17: the four read paths EXAMINE while every manage operation SELECTs.
    /// That is the difference between a legal STORE and an illegal one.
    #[test]
    fn read_examines_and_manage_selects() {
        let mut message = BTreeMap::new();
        message.insert(7, message_with_attachment());
        let fake = Fake {
            message,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let _read = handler.read("7", false);
        let _download = handler.attachments("7", None);
        assert!(sent(&calls, "EXAMINE INBOX"));
        assert!(!sent(&calls, "SELECT INBOX"));
        let _manage = handler.manage("mark_read", "7", None);
        assert!(sent(&calls, "SELECT INBOX"));
    }

    /// v1's delete branch (`:542-546`): `UID STORE +FLAGS (\Deleted)` then
    /// `UID EXPUNGE <id>` — wire probe 13's per-UID expunge, not a bulk one. The
    /// answer is v1's three keys (`:546`).
    #[test]
    fn delete_stores_then_expunges_and_names_the_operation() {
        let (handler, calls) = session(Fake::default(), Some("noise"));
        let out = handler.manage("delete", "7", None);
        assert_eq!(out["success"].as_bool(), Some(true));
        assert_eq!(out["uid"].as_i64(), Some(7));
        assert_eq!(out["operation"].as_str(), Some("delete"));
        assert_eq!(out.as_object().map(Map::len), Some(3));
        let calls = transcript(&calls);
        let stored = calls.iter().position(|call| call == "DELETE [7]");
        let expunged = calls.iter().position(|call| call == "EXPUNGE [7]");
        assert_eq!(
            stored.and_then(|at| expunged.map(|later| at < later)),
            Some(true)
        );
    }

    /// v1 `mark_read` and `mark_important` go through `set_flags`, which is REPLACE
    /// — `UID STORE <id> FLAGS (\Seen)` — not add (wire probe 13, `:549`). The flag
    /// text is v1's `b"\\Seen"` and `b"\\Flagged"` without the bytes prefix.
    #[test]
    fn the_flag_operations_replace_rather_than_add() {
        let (handler, calls) = session(Fake::default(), Some("noise"));
        let _read = handler.manage("mark_read", "7", None);
        assert!(sent(&calls, &format!("FLAGS [7] {:?}", ["\\Seen"])));
        let _important = handler.manage("mark_important", "7", None);
        assert!(sent(&calls, &format!("FLAGS [7] {:?}", ["\\Flagged"])));
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.contains("+FLAGS"))
        );
    }

    /// v1 `move_to_spam` (`:556-566`): the junk mailbox is resolved by name (probe
    /// 3, probe 4) and quoted verbatim into the MOVE; with no junk mailbox the
    /// answer is v1's returned sentence at `:558` and no command goes out.
    #[test]
    fn move_to_spam_resolves_the_junk_mailbox_by_name() {
        let fake = Fake {
            folders: vec![folder("INBOX"), folder("Junk")],
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.manage("move_to_spam", "7", None);
        assert_eq!(out["operation"].as_str(), Some("move_to_spam"));
        assert!(sent(&calls, "LIST"));
        assert!(sent(&calls, "MOVE [7] Junk"));
        let (handler, calls) = session(Fake::default(), Some("noise"));
        let out = handler.manage("move_to_spam", "7", None);
        assert_eq!(out["error"].as_str(), Some(NO_SPAM_FOLDER));
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.starts_with("MOVE"))
        );
    }

    /// Probe 16: v1's rejection at `:537` is `sorted(_valid_ops)` joined with
    /// `", "` — here it is rendered from the registry, so it cannot drift from the
    /// operations that actually exist. v1's `is None` UID guard (`:531`) means an
    /// empty UID is an integer error, and `"0"` is a UID.
    #[test]
    fn an_unknown_operation_renders_the_registry_and_sends_nothing() {
        let (handler, calls) = session(Fake::default(), Some("noise"));
        let out = handler.manage("archive", "7", None);
        assert_eq!(
            out["error"].as_str(),
            Some("operation must be one of: delete, mark_important, mark_read, move_to_spam")
        );
        assert!(transcript(&calls).is_empty());
        assert_eq!(
            handler.manage("delete", "", None)["error"].as_str(),
            Some("uid must be an integer")
        );
        assert_eq!(
            handler.manage("delete", "0", None)["success"].as_bool(),
            Some(true)
        );
    }

    /// Probe 18: `to`, `subject` and `body` are each stripped and all three are
    /// required (`:459-462`); the append carries v1's two flags (`:468`) into the
    /// mailbox `_find_drafts_folder` named, and the answer is the four-key echo
    /// (`:469-471`).
    #[test]
    fn draft_appends_with_v1s_flags_into_the_named_mailbox() {
        let fake = Fake {
            folders: vec![folder("INBOX"), folder("Drafts")],
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.draft("  alice@example.com  ", "  Hi  ", "  Body  ");
        assert_eq!(out["success"].as_bool(), Some(true));
        assert_eq!(out["to"].as_str(), Some("alice@example.com"));
        assert_eq!(out["subject"].as_str(), Some("Hi"));
        assert_eq!(out["folder"].as_str(), Some("Drafts"));
        assert_eq!(out.as_object().map(Map::len), Some(4));
        assert!(sent(
            &calls,
            &format!("APPEND Drafts {:?}", [r"\Draft", r"\Seen"])
        ));
        let out = handler.draft("  ", "Hi", "Body");
        assert_eq!(
            out["error"].as_str(),
            Some("to, subject, and body are required")
        );
    }

    /// v1 `:466`: a server with no Drafts mailbox gets v1's sentence, and nothing
    /// is APPENDed.
    #[test]
    fn a_missing_drafts_mailbox_is_reported_in_v1s_words() {
        let fake = Fake {
            folders: vec![folder("INBOX")],
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.draft("alice@example.com", "Hi", "Body");
        assert_eq!(
            out["error"].as_str(),
            Some("No drafts folder found on this mail server")
        );
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.starts_with("APPEND"))
        );
    }

    /// v1 `download_attachments` (`:428-451`): the same FETCH as read, the parts on
    /// disk, and `{files, uid, count}` (`:448`) with `extract_attachments`' four
    /// keys per file (`path`, `filename`, `size`, `mime`).
    #[test]
    fn download_attachments_reports_files_uid_and_count() {
        let mut message = BTreeMap::new();
        message.insert(7, message_with_attachment());
        let fake = Fake {
            message,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let dir = attachment_dir(7);
        let out = handler.attachments("7", Some(&dir.to_string_lossy()));
        assert_eq!(out["uid"].as_i64(), Some(7));
        assert_eq!(out["count"].as_i64(), Some(1));
        let files = out["files"].as_array().cloned().unwrap_or_default();
        assert_eq!(files.len(), 1);
        let mut keys: Vec<String> = files[0]
            .as_object()
            .cloned()
            .unwrap_or_default()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            ["filename", "mime", "path", "size"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<String>>()
        );
        assert_eq!(files[0]["filename"].as_str(), Some("report.pdf"));
        assert!(std::path::Path::new(files[0]["path"].as_str().unwrap_or_default()).is_file());
        std::fs::remove_dir_all(&dir).unwrap_or(());
        assert!(sent(&calls, &format!("FETCH [7] [\"{FETCH_RFC822}\"]")));
        assert!(sent(&calls, "EXAMINE INBOX"));
    }

    /// The classifier the triage filter needs to be exercised for real: it answers from
    /// the row's own UID, so some rows survive `triage: actionable` and some do not.
    struct EvenActionable;

    impl EmailTriage for EvenActionable {
        fn classify(&self, item: &Map<String, Value>) -> Option<String> {
            let uid = item.get("uid").and_then(Value::as_i64).unwrap_or_default();
            (uid % 2 == 0).then(|| "actionable".to_string())
        }
    }

    /// The one line this seam is judged on. Every filter is present at once and the
    /// `SEARCH` the server is handed carries six criteria in v1's own order — FROM,
    /// SUBJECT, TEXT, SINCE, BEFORE, UNANSWERED (`:335-352`) — with `triage` nowhere on
    /// it, because v1 only ever filters rows with it (`:353-355`, `:370-371`). The echo
    /// is v1's `query` dict, dates as the caller wrote them (`:346`) and `unanswered`
    /// as a bare `true` (`:352`).
    #[test]
    fn every_filter_reaches_the_server_in_v1s_own_order() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let list = [
            SearchCriterion::Sender("ada@example.com".to_string()),
            SearchCriterion::Subject("Q4 report".to_string()),
            SearchCriterion::Keyword("invoice".to_string()),
            SearchCriterion::DateFrom("2026-12-01".to_string()),
            SearchCriterion::DateTo("2026-12-05".to_string()),
            SearchCriterion::Unanswered,
            SearchCriterion::Triage("actionable".to_string()),
        ];
        let out = handler.search(&list, 10);
        let line = transcript(&calls)
            .into_iter()
            .find(|call| call.starts_with("SEARCH "))
            .unwrap_or_default();
        assert_eq!(
            line,
            "SEARCH FROM ada@example.com SUBJECT \"Q4 report\" TEXT \"invoice\" \
             SINCE 01-Dec-2026 BEFORE 05-Dec-2026 UNANSWERED"
        );
        // v1's `date_to` is the BEFORE arm (`:348`), never a second SINCE.
        assert!(line.contains("BEFORE 05-Dec-2026"), "{line}");
        let query = out["query"].as_object().cloned().unwrap_or_default();
        assert_eq!(query.len(), 7);
        assert_eq!(query["sender"].as_str(), Some("ada@example.com"));
        assert_eq!(query["subject"].as_str(), Some("Q4 report"));
        assert_eq!(query["keyword"].as_str(), Some("invoice"));
        assert_eq!(query["date_from"].as_str(), Some("2026-12-01"));
        assert_eq!(query["date_to"].as_str(), Some("2026-12-05"));
        assert_eq!(query["unanswered"], Value::Bool(true));
        assert_eq!(query["triage"].as_str(), Some("actionable"));
    }

    /// The defect this path had: a filter carrying a space was two filters in the old
    /// string encoding, so a display-name sender lost its address. Here it is one
    /// quoted token, escaped the way IMAPClient's `_quoted.maybe` escapes it, and the
    /// echo gives the caller's string back whole.
    #[test]
    fn a_sender_with_a_space_and_a_quote_is_one_token() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, None);
        let sender = r#"Ada "DJ" Lovelace <ada@example.com>"#;
        let out = handler.search(&[SearchCriterion::Sender(sender.to_string())], 10);
        assert!(
            sent(
                &calls,
                r#"SEARCH FROM "Ada \"DJ\" Lovelace <ada@example.com>""#
            ),
            "{:?}",
            transcript(&calls)
        );
        assert_eq!(out["query"]["sender"].as_str(), Some(sender));
        // v1 strips the param before it tests and echoes it (`:330`), so padding is
        // not part of the filter — but the interior space and quote still are.
        let padded = handler.search(&[SearchCriterion::Sender(format!("  {sender}  "))], 10);
        assert_eq!(padded["query"]["sender"].as_str(), Some(sender));
    }

    /// IMAPClient encodes every SEARCH token as us-ascii (`imapclient.py:1875`), so a
    /// non-ASCII filter never reaches a server. It is refused with v1's error shape
    /// (`:386`) rather than sent as UTF-8 the server would answer `BAD` to, and the
    /// text names the offending character the way CPython does (probe S3).
    #[test]
    fn a_non_ascii_filter_is_refused_and_not_mangled() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.search(
            &[SearchCriterion::Subject("caf\u{e9} au lait".to_string())],
            10,
        );
        let error = out["error"].as_str().unwrap_or_default();
        assert!(
            error.starts_with("'ascii' codec can't encode character '\\xe9' in position 3"),
            "{error}"
        );
        assert!(error.ends_with("ordinal not in range(128)"), "{error}");
        assert_eq!(out.as_object().map(Map::len), Some(1));
        // The mailbox was opened (`:327` precedes the filter building), the search was
        // not: no criterion line went out, and nothing was fetched.
        assert!(sent(&calls, "EXAMINE INBOX"));
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.starts_with("SEARCH "))
        );
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.starts_with("FETCH "))
        );
    }

    /// v1's `_imap_date` (`:83-88`) has two arms and both are reproduced: the first ten
    /// characters of an ISO value are parsed and re-rendered `%d-%b-%Y`, and anything
    /// else is returned untouched — a value already in IMAP form survives as itself
    /// (probes 1 and 4).
    #[test]
    fn imap_date_renders_the_iso_arm_and_passes_the_other_through() {
        assert_eq!(ImapHandler::date_text("2026-12-01"), "01-Dec-2026");
        assert_eq!(
            ImapHandler::date_text("2026-12-01T09:30:00+00:00"),
            "01-Dec-2026"
        );
        assert_eq!(ImapHandler::date_text("01-Dec-2026"), "01-Dec-2026");
        assert_eq!(ImapHandler::date_text("nope"), "nope");
        assert_eq!(ImapHandler::date_text(""), "");
        assert_eq!(ImapHandler::date_text("31-Dec-2026"), "31-Dec-2026");
        // Only the first ten characters are looked at, which is what makes v1's
        // datetime strings collapse onto the day (`:85-87`).
        assert_eq!(
            ImapHandler::date_text("2026-12-01 not a time at all"),
            "01-Dec-2026"
        );
    }

    /// The oracle table for `_imap_date` (`imap_handler.py:83-88`), every row copied
    /// out of what the probes printed: S1 for the two arms, S4 for the field shapes
    /// that ten-character slice has to satisfy. The passthrough rows are written as the
    /// value itself, so a port that trimmed, folded or reformatted one of them fails
    /// here rather than sending a token v1 never sent.
    #[test]
    fn the_oracle_table_of_v1s_date_arms() {
        let rendered: [(&str, &str); 16] = [
            ("2026-12-01", "01-Dec-2026"),
            ("2026-12-01T09:30:00Z", "01-Dec-2026"),
            ("2026-12-01T2", "01-Dec-2026"),
            ("2026-12-01 extra", "01-Dec-2026"),
            ("2026-12-01 ", "01-Dec-2026"),
            ("2026-1-5", "05-Jan-2026"),
            ("2026-11-5", "05-Nov-2026"),
            ("2026-12-1", "01-Dec-2026"),
            ("2026-1- 5", "05-Jan-2026"),
            ("0001-01-01", "01-Jan-0001"),
            ("0001-1-1", "01-Jan-0001"),
            ("0099-12-31", "31-Dec-0099"),
            ("0100-01-01", "01-Jan-0100"),
            ("1899-12-31", "31-Dec-1899"),
            ("1969-07-20", "20-Jul-1969"),
            ("2024-02-29", "29-Feb-2024"),
        ];
        for (given, want) in rendered {
            assert_eq!(ImapHandler::date_text(given), want, "first arm: {given}");
        }
        let untouched: [&str; 19] = [
            "01-Dec-2026",
            "05-Dec-2026",
            "next week",
            "",
            "   ",
            "2026-13-01",
            "2026-02-30",
            "2026-12-32",
            "2023-02-29",
            "2026-00-10",
            "2026-12-00",
            "2026-12-1x",
            "26-12-01",
            "0000-01-01",
            "+2026-12-01",
            "20260101",
            "  2026-12-01  ",
            "2026-1-5 ",
            "12345-12-01",
        ];
        for given in untouched {
            assert_eq!(
                ImapHandler::date_text(given),
                given,
                "second arm: {given:?}"
            );
        }
        // 9999 is the far end CPython renders and this parse reaches (S1).
        assert_eq!(ImapHandler::date_text("9999-12-31"), "31-Dec-9999");
    }

    /// The passthrough arm cannot be put on this wire — `Search::Since` carries epoch
    /// seconds, not a token — so a non-date is refused here with v1's own error shape
    /// instead of being sent for the server to answer `BAD` to. Divergence D3.
    #[test]
    fn a_date_that_is_not_a_date_is_refused_before_the_wire() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.search(&[SearchCriterion::DateFrom("last tuesday".to_string())], 10);
        assert_eq!(
            out["error"].as_str(),
            Some("date_from must be a date: last tuesday")
        );
        assert!(
            !transcript(&calls)
                .iter()
                .any(|call| call.starts_with("SEARCH "))
        );
        let back = handler.search(&[SearchCriterion::DateTo("sometime".to_string())], 10);
        assert_eq!(
            back["error"].as_str(),
            Some("date_to must be a date: sometime")
        );
    }

    /// v1 reads an empty or whitespace-only param as absent (`:330-334`, the `.strip()`
    /// then `if sender:` shape), so a call that carries every key but no values is the
    /// no-criteria call: the 7-day window goes on the wire as `SINCE dd-Mmm-yyyy` and
    /// the echo gains the window start as a `%Y-%m-%d` the caller never typed
    /// (`:356-359`).
    #[test]
    fn empty_params_are_absent_so_the_window_answers() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let list = [
            SearchCriterion::Sender(String::new()),
            SearchCriterion::Subject("   ".to_string()),
            SearchCriterion::Keyword(String::new()),
            SearchCriterion::DateFrom(" ".to_string()),
            SearchCriterion::DateTo(String::new()),
            SearchCriterion::Triage(String::new()),
        ];
        let out = handler.search(&list, 10);
        let window = ImapHandler::window();
        assert!(
            sent(&calls, &format!("SEARCH SINCE {}", imap_date(window))),
            "{:?}",
            transcript(&calls)
        );
        assert_eq!(out["query"].as_object().map(Map::len), Some(1));
        assert_eq!(
            out["query"]["date_from"].as_str(),
            Some(ImapHandler::date_from(window).as_str())
        );
        assert_eq!(out["query"]["date_from"].as_str().map(str::len), Some(10));
    }

    /// `triage` is not a wire criterion, so on its own it leaves v1's `criteria` list
    /// empty and the fallback still fires (`:353-359`): the window is searched and the
    /// echo carries both the filter and the invented `date_from`.
    #[test]
    fn a_triage_only_search_still_runs_on_the_window() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Triage("actionable".to_string())], 10);
        let line = transcript(&calls)
            .into_iter()
            .find(|call| call.starts_with("SEARCH "))
            .unwrap_or_default();
        assert_eq!(
            line,
            format!("SEARCH SINCE {}", imap_date(ImapHandler::window()))
        );
        let query = out["query"].as_object().cloned().unwrap_or_default();
        assert_eq!(query.len(), 2);
        assert_eq!(query["triage"].as_str(), Some("actionable"));
        assert!(query.contains_key("date_from"));
    }

    /// The order of the two cuts, both pinned by v1: the cap is the tail slice taken
    /// BEFORE the filter (`:361`), so 25 ids means 16..=25 are fetched and the oldest
    /// nine are never touched; `count` is counted AFTER the filter (`:383`), so it is
    /// five here — under the cap, and not the ten rows the server was asked for.
    #[test]
    fn triage_filters_after_the_cap_and_count_follows() {
        let ids: Vec<i64> = (1..=25).collect();
        let (headers, structure) = listed(&ids);
        let fake = Fake {
            ids,
            headers,
            structure,
            ..Fake::default()
        };
        let calls = Arc::clone(&fake.calls);
        let handler = ImapHandler::new(
            Box::new(fake),
            Arc::new(EvenActionable),
            Arc::new(ScriptedMessage),
        );
        let newest: Vec<i64> = (16..=25).collect();
        let out = handler.search(
            &[
                SearchCriterion::Keyword("invoice".to_string()),
                SearchCriterion::Triage("actionable".to_string()),
            ],
            10,
        );
        assert!(sent(
            &calls,
            &format!("FETCH {newest:?} [\"RFC822.HEADER\", \"BODYSTRUCTURE\"]")
        ));
        assert!(!sent(&calls, "FETCH [1, 2"), "{:?}", transcript(&calls));
        let emails = out["emails"].as_array().cloned().unwrap_or_default();
        assert_eq!(emails.len(), 5);
        assert_eq!(out["count"].as_i64(), Some(5));
        assert!(out["count"].as_i64() < Some(10));
        // v1's `sorted(reverse=True)` (`:366`) survives the filter: newest first.
        let uids = emails
            .iter()
            .map(|email| email["uid"].as_i64().unwrap_or_default())
            .collect::<Vec<i64>>();
        assert_eq!(
            uids,
            newest
                .iter()
                .rev()
                .copied()
                .filter(|uid| uid % 2 == 0)
                .collect::<Vec<i64>>()
        );
        assert_eq!(out["query"]["triage"].as_str(), Some("actionable"));
        assert_eq!(out["query"]["keyword"].as_str(), Some("invoice"));
    }

    /// v1 lower-cases the filter once (`:353`) and compares it to the label the
    /// classifier answered, so an uppercase filter matches the lowercase label and the
    /// echo carries what v1's dict carried: the folded text.
    #[test]
    fn the_triage_filter_is_folded_the_way_v1_folds_it() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Triage("ACTIONABLE".to_string())], 10);
        assert_eq!(out["count"].as_i64(), Some(1));
        assert_eq!(out["query"]["triage"].as_str(), Some("actionable"));
        assert!(sent(&calls, "EXAMINE INBOX"));
    }

    /// …and a whitespace-only filter is a filter, not an absent one (`:353` is
    /// `(… or "").lower()`, with no strip): v1 echoes the padding and every row fails
    /// `item["triage"] != triage_filter` (`:370-371`), so the listing comes back empty
    /// while the search itself still ran on the window.
    #[test]
    fn a_whitespace_triage_filters_every_row_out_and_is_echoed_padded() {
        let (headers, structure) = listed(&[4, 3]);
        let fake = Fake {
            ids: vec![4, 3],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Triage("   ".to_string())], 10);
        assert_eq!(out["count"].as_i64(), Some(0));
        assert_eq!(out["emails"].as_array().map(Vec::len), Some(0));
        assert_eq!(out["query"]["triage"].as_str(), Some("   "));
        // v1's `criteria` list never held the filter, so the window fallback fired.
        assert_eq!(
            transcript(&calls)
                .into_iter()
                .find(|call| call.starts_with("SEARCH "))
                .unwrap_or_default(),
            format!("SEARCH SINCE {}", imap_date(ImapHandler::window()))
        );
        assert!(
            out["query"]
                .as_object()
                .is_some_and(|query| query.contains_key("date_from"))
        );
    }

    /// Unanswered is a bare keyword criterion (`:350-352`) — no token, no quoting — and
    /// it is the only filter v1 echoes as a boolean rather than as a string.
    #[test]
    fn unanswered_is_a_bare_criterion_and_a_boolean_echo() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("noise"));
        let out = handler.search(&[SearchCriterion::Unanswered], 10);
        assert_eq!(
            transcript(&calls)
                .into_iter()
                .find(|call| call.starts_with("SEARCH "))
                .unwrap_or_default(),
            "SEARCH UNANSWERED"
        );
        assert_eq!(out["query"]["unanswered"], Value::Bool(true));
        assert_eq!(out["query"].as_object().map(Map::len), Some(1));
    }

    /// The two helpers the whole mapping is keyed on: `key` is v1's param name and the
    /// echo key (`:337-355`), and `is_criterion` is v1's `if` — false for a whitespace
    /// value, false for `triage`, which never reaches the server.
    #[test]
    fn criterion_keys_and_the_absent_test_follow_v1() {
        assert_eq!(SearchCriterion::Sender("x".into()).key(), "sender");
        assert_eq!(SearchCriterion::Subject("x".into()).key(), "subject");
        assert_eq!(SearchCriterion::Keyword("x".into()).key(), "keyword");
        assert_eq!(SearchCriterion::DateFrom("x".into()).key(), "date_from");
        assert_eq!(SearchCriterion::DateTo("x".into()).key(), "date_to");
        assert_eq!(SearchCriterion::Unanswered.key(), "unanswered");
        assert_eq!(SearchCriterion::Triage("x".into()).key(), "triage");
        for value in ["", "   "] {
            assert!(!SearchCriterion::Sender(value.into()).is_criterion());
            assert!(!SearchCriterion::Subject(value.into()).is_criterion());
            assert!(!SearchCriterion::Keyword(value.into()).is_criterion());
            assert!(!SearchCriterion::DateFrom(value.into()).is_criterion());
            assert!(!SearchCriterion::DateTo(value.into()).is_criterion());
        }
        assert!(SearchCriterion::Unanswered.is_criterion());
        // `triage` is v1's seventh param and never one of its `criteria` (`:353-355`),
        // so `is_criterion` — the wire test — is false for it, while `echo_of` still
        // echoes it and `row_filter` still filters rows with it.
        assert!(!SearchCriterion::Triage("actionable".into()).is_criterion());
        assert_eq!(
            ImapHandler::wire_of(&SearchCriterion::Triage("actionable".into())).unwrap_or_default(),
            None
        );
        assert_eq!(
            ImapHandler::wire_of(&SearchCriterion::Sender(" ".into())).unwrap_or_default(),
            None
        );
    }

    /// The seven v1 filters, mapped one to one onto the wire shapes (`:335-352`):
    /// FROM, SUBJECT, TEXT, SINCE, BEFORE, UNANSWERED, and nothing for `triage`. The
    /// `Search::All` arm is not v1's — it belongs to the ingest window — so a search
    /// never silently degrades to it.
    #[test]
    fn criteria_map_onto_the_six_wire_shapes_and_no_more() {
        let mapped = |criterion: SearchCriterion| {
            ImapHandler::wire_of(&criterion)
                .unwrap_or_default()
                .map(|shape| shape.to_imap())
        };
        assert_eq!(
            mapped(SearchCriterion::Sender("a@b.c".into())),
            Some("FROM a@b.c".to_string())
        );
        assert_eq!(
            mapped(SearchCriterion::Subject("Q4".into())),
            Some("SUBJECT Q4".to_string())
        );
        assert_eq!(
            mapped(SearchCriterion::Keyword("invoice".into())),
            Some("TEXT \"invoice\"".to_string())
        );
        assert_eq!(
            mapped(SearchCriterion::DateFrom("2026-12-01".into())),
            Some("SINCE 01-Dec-2026".to_string())
        );
        assert_eq!(
            mapped(SearchCriterion::DateTo("2026-12-05".into())),
            Some("BEFORE 05-Dec-2026".to_string())
        );
        assert_eq!(
            mapped(SearchCriterion::Unanswered),
            Some("UNANSWERED".to_string())
        );
        assert_eq!(mapped(SearchCriterion::Triage("actionable".into())), None);
        assert_eq!(mapped(SearchCriterion::Keyword(" ".into())), None);
    }

    /// The seam at `capabilities/ports.rs:365` carries a `limit`; v1's cap is
    /// deliberately not one (`imap_handler.py:52-53`: a model-controlled limit is an
    /// unbounded mailbox dump). The reconciliation is `min(limit, SEARCH_LIMIT)` in
    /// `search_email`, and it has to hold at the wire and not only in the output: a
    /// caller asking for 500 still FETCHes the newest ten. Without this pin a later
    /// "improvement" that trusts the caller's limit reintroduces the dump v1 refused.
    #[test]
    fn a_limit_above_the_cap_still_answers_ten() {
        let ids: Vec<i64> = (1..=25).collect();
        let (headers, structure) = listed(&ids);
        let fake = Fake {
            ids,
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, Some("actionable"));
        let out = handler.search(&[SearchCriterion::Keyword("invoice".into())], 500);
        let newest: Vec<i64> = (16..=25).collect();
        assert!(
            sent(
                &calls,
                &format!("FETCH {newest:?} [\"RFC822.HEADER\", \"BODYSTRUCTURE\"]")
            ),
            "{:?}",
            transcript(&calls)
        );
        assert!(!sent(&calls, "FETCH [1, 2"));
        assert_eq!(
            out["emails"].as_array().cloned().unwrap_or_default().len(),
            10
        );
        assert_eq!(out["count"].as_i64(), Some(10));
    }

    /// Probe 24, pinned. With no classifier at all every row carries v1's default
    /// label (`triage_of`'s `unwrap_or_else`), so a filter asking for any other label
    /// drops every row (`:370-371`). In v1 a failing triage was an exception and the
    /// whole call came back as `{"error": …}` (`:383-385`); this seam has no
    /// exception path, so the honest answer is an empty list and a `count` of zero —
    /// with the search itself still sent, so nobody later "fixes" this into silently
    /// dropping the query.
    #[test]
    fn an_absent_classifier_under_another_filter_answers_zero() {
        let (headers, structure) = listed(&[4]);
        let fake = Fake {
            ids: vec![4],
            headers,
            structure,
            ..Fake::default()
        };
        let (handler, calls) = session(fake, None);
        let out = handler.search(&[SearchCriterion::Triage("actionable".into())], 10);
        assert!(
            sent(
                &calls,
                &format!("SEARCH SINCE {}", imap_date(ImapHandler::window()))
            ),
            "{:?}",
            transcript(&calls)
        );
        assert_eq!(
            out["emails"].as_array().cloned().unwrap_or_default().len(),
            0
        );
        assert_eq!(out["count"].as_i64(), Some(0));
        assert_eq!(out.get("error"), None);
    }
}
