//! Hand-rolled IMAP4rev1 connection layer — v1
//! `backend/capabilities/mail_capability/imap_handler.py:23-36` (the
//! `_ImapClient` protocol every IMAP call goes through), `:270-280`
//! (`ImapHandler.open_client`, the connection factory) and the twelve call
//! sites v1 makes against it: `:68` `list_folders`, `:288`/`:327`/`:401`/
//! `:437`/`:543`/`:548`/`:552`/`:556`/`:568` `select_folder`, `:290`/`:360`
//! `search`, `:293`/`:364`/`:402`/`:438` `fetch`, `:468` `append`, `:544`/
//! `:564` `delete_messages`, `:545`/`:565` `expunge`, `:549`/`:553`
//! `set_flags`, `:561` `move`, `:563` `copy`, `:275` `login` and the
//! `logout()` the callers reach through the context manager. The MIME half
//! that consumes what `fetch` hands back is already ported in
//! [`crate::capabilities::mail::mime_body`]; what lives here is the socket,
//! the protocol and nothing above it.
//!
//! Why hand-rolled, on the ladder (framework native → crate → build): nothing
//! in std or laravel-rust speaks IMAP; there is no IMAP crate in the graph —
//! `cargo tree -e no-dev` answers `imap` with nothing — and adding one (imap
//! protocol family, or the async ones) buys a stack we do not want for a
//! synchronous capability layer. TLS, unlike IMAP, *is* already in the graph:
//! rustls 0.23.48 with features `ring,std,tls12`, compiled for sqlx
//! (runtime-tokio-rustls) and reqwest → hyper-rustls, so declaring it directly
//! adds zero packages to Cargo.lock (measured at this HEAD: `grep -c
//! '^name =' Cargo.lock` 400 → 400, and the whole lock diff is the two new
//! edges in chalie's own dependency list; `cargo tree -e no-dev | wc -l`
//! 1063 → 1067 — four lines, not two, because rustls prints `(*)` at its new
//! edge while rustls-native-certs' two existing children (rustls-pki-types,
//! security-framework) are re-printed under it). `ring` is the crypto
//! provider, because it is the one already in the build at every edge, so
//! there is no second TLS or crypto stack. Blocking std I/O, no tokio: the
//! capability layer is synchronous and v1's timeout semantics are a socket
//! timeout.
//!
//! What is here: the transport (`TcpStream`, or the same stream wrapped in
//! rustls with the OS trust store and hostname verification), the tagged
//! command/response engine (tags, untagged accumulation, continuations,
//! literals), the response grammar (completion + response code, `* n
//! EXISTS/RECENT`, `* SEARCH`, `* n FETCH (...)` with literals inside, `LIST`
//! with quoted and literal names, `CAPABILITY`, `ENABLE`, `STATUS`, `BYE`),
//! and all twelve protocol methods against real IMAP4rev1 syntax.
//!
//! What is deferred, with the v1 range: `ImapHandler`'s own logic — the
//! watermark ingest loop (`imap_handler.py:287-315`), `search`'s limit and
//! header-only fetch shape (`:325-345`), `read_email`/`download_attachments`
//! (`:399-455`), `_find_folder`/`_find_spam_folder`/`_find_drafts_folder`
//! (`:57-88`, which are folder-name heuristics over `list_folders` output,
//! protocol-independent — v1 builds no folder path of its own, every folder it
//! names is a bare name that came out of that `LIST`),
//! `draft_email`/`send_email` (`:457-530`, SMTP is a sibling stage),
//! `manage_email`'s operation switch (`:530-570`) and `SmtpCreds` (`:38-45`).
//! All of that is 3b: it belongs behind the [`crate::ports::ImapMail`] seam,
//! not in the wire layer. The body-structure *decoder* (what `BODYSTRUCTURE`
//! means) is 3c: `fetch` here returns the raw item, and
//! `mime_body::parse_headers` consumes the `RFC822.HEADER` bytes exactly as
//! v1 feeds them at `imap_handler.py:297`.
//!
//! Probes. Everything below was run against the reference implementation —
//! CPython 3.14.6 `imaplib` and the `imapclient` 4.3.0 that v1 actually calls
//! at `imap_handler.py:274` — either by reading its source or by driving it
//! over a scripted in-process server; nothing here is guessed. Provenance of
//! the second one, because it is not installed where the system interpreter
//! looks (`import imapclient` raises `ModuleNotFoundError` there, and v1 does
//! not pin it in any requirements file): it was installed outside this repo
//! with `pip install --target /private/tmp/imcp imapclient` and probed as
//! `PYTHONPATH=/private/tmp/imcp python3`, reading `/private/tmp/imcp/imapclient/*.py`
//! and driving `/private/tmp/imcp/imapclient/imapclient.py` against a
//! `127.0.0.1:0` server; `imapclient-4.3.0.dist-info/METADATA` in that tree
//! answers `Version: 4.3.0`. Where a claim came from the source alone it is
//! cited by file and line; where it came from a live drive the observed bytes
//! are quoted.
//!
//! 1.  v1's reference is `imapclient.IMAPClient(host, port=port, ssl=tls,
//!     timeout=timeout)` (`imap_handler.py:274`), not imaplib directly. Driven
//!     over a fake server, the twelve protocol methods turn into exactly
//!     these commands: `LOGIN u "p"`, `SELECT "INBOX"`, `EXAMINE "INBOX"`,
//!     `UID SEARCH UID 100:*`, `UID SEARCH SINCE 01-Dec-2026`,
//!     `UID FETCH 99 (RFC822.HEADER BODYSTRUCTURE)`,
//!     `UID STORE 99 FLAGS (\Seen)`, `UID STORE 99 +FLAGS (\Deleted)`,
//!     `UID EXPUNGE 99`, `UID MOVE 99 "Junk"`, `UID COPY 99 "Junk"`,
//!     `LIST "" "*"`, `APPEND "Drafts" (\Draft \Seen) {15}` + the literal,
//!     `LOGOUT`.
//! 2.  Ports: `IMAPClient.__init__` answers `port = port or (ssl and 993 or
//!     143)`; imaplib's own constants are `IMAP4_PORT = 143` and
//!     `IMAP4_SSL_PORT = 993`. v1 always passes the port from its provider
//!     config, so the default only matters for us: tls on → 993, tls off →
//!     143 ([`ImapConnection::open`]).
//! 3.  Tags: imaplib builds `tagpre = Int2AP(random.randint(4096, 65535))` —
//!     four uppercase letters, probed as `4096 → BAAA`, `5000 → BDII`,
//!     `65535 → PPPP` — and `tagnum` starts at 0 and is formatted *before* it
//!     is incremented, so the first command on a connection carries `0`: the
//!     observed command sequence was `OBLG0 CAPABILITY`, `OBLG1 LOGIN ...`,
//!     `OBLG2 SELECT INBOX`, `OBLG3 UID SEARCH UID 101:*`. A tag is never
//!     reused on a connection. Its response matcher is
//!     `tagre = br'(?P<tag>'+tagpre+br'\d+) (?P<type>[A-Z]+) (?P<data>.*)'`,
//!     and `.` does not cross CR or LF, which is why a completion is only
//!     recognised at a line boundary. Our counter starts at 1
//!     ([`ImapConnection::next_tag`]): the tag is opaque and both schemes are
//!     monotonic and unique per connection, so nothing observable depends on
//!     the offset.
//! 4.  Timeout: v1 hands `timeout` (default 30, `imap_handler.py:271`) to
//!     imaplib, which is a *socket* timeout — per read and per write, not per
//!     turn. Same shape here: `set_read_timeout` + `set_write_timeout` +
//!     `set_nodelay(true)` (std's name). Divergence, deliberate: a fresh
//!     CPython socket has Nagle *on* — `getsockopt(TCP_NODELAY)` answers 0 —
//!     so imaplib never disables it; we do, because IMAP commands are small
//!     and the turn waits on the answer.
//! 5.  `select_folder(folder, readonly=False)` sends SELECT; `readonly=True`
//!     sends EXAMINE (`imap_handler.py:25`, and v1 asks for readonly at `:288`
//!     etc.). imaplib remembers the intent in `is_readonly`, and IMAPClient
//!     reads the server's `[READ-ONLY]` code out of the untagged `* OK` lines
//!     (`imapclient.py:841` `_process_select_response`). Probed: SELECT →
//!     `('OK', [b'4'])` with `* 4 EXISTS`; EXAMINE → readonly set. The code may
//!     ride on the tagged completion instead — probed with only
//!     `KEOJ2 OK [READ-ONLY] EXAMINE completed` carrying it, and imaplib folds
//!     a completion's `[...]` code into `untagged_responses`, so IMAPClient
//!     still saw `b'READ-ONLY': [b'']`. Either source is read here.
//! 6.  `search` takes criteria *tokens*, not one string: `["UID", "101:*"]`
//!     and `["SINCE", "01-Dec-2026"]` (`imap_handler.py:290`) become
//!     `UID SEARCH UID 101:*` and `UID SEARCH SINCE 01-Dec-2026`.
//!     IMAPClient's `_raw_command(..., uid=True)` (`imapclient.py:1701`) is
//!     what puts `UID ` in front of SEARCH/STORE/FETCH/MOVE/COPY/EXPUNGE.
//!     An empty `* SEARCH` line gives `[]`.
//! 7.  FETCH keying (`imapclient/response_parser.py:109-168`): the untagged
//!     number is always kept under `SEQ`, the dict key is the `UID` item when
//!     the response carries one, otherwise the untagged number; item names are
//!     upper-cased; an odd number of items inside `(...)` raises
//!     `ProtocolError("uneven number of response items")`.
//! 8.  v1's protocol annotates fetch as
//!     `dict[int, dict[bytes, bytes]]` (`imap_handler.py:27`) — keyed by the
//!     `int` UID, values raw `bytes` — but IMAPClient hands back typed values —
//!     `INTERNALDATE` → datetime, `ENVELOPE` → tuple, `BODYSTRUCTURE` →
//!     `BodyData`. We keep the wire form ([`FetchValue`]) because the only
//!     items v1 reads (`RFC822.HEADER`, `RFC822`, `BODYSTRUCTURE`) are used
//!     as bytes anyway.
//! 9.  Literal timing has two shapes. A `{N}` at the end of a *command* line
//!     means: write the line, wait for `+ `, then write N octets. IMAPClient
//!     skips the wait when the server advertises `LITERAL+`
//!     (`imapclient.py:1713`). A `{N}` inside an *untagged response* is
//!     followed immediately by N raw octets — no continuation, and the bytes
//!     are part of that response line — CPython 3.14.6's loop is
//!     `imaplib.py:1256-1274`: `data = self.read(size)`, then
//!     `dat = self._get_line()` for the trailer (probe 22). We always wait for `+`
//!     on the send side: correct without LITERAL+, and it keeps one code path.
//! 10. imaplib caps a line at `_MAXLINE = 1_000_000`: `readline` (379-412)
//!     stops accumulating at the cap and then raises `self.error` — not
//!     `abort` — with `"got more than 1000000 bytes"`. A literal has no cap of
//!     its own: `read` (339-376) takes whatever the socket hands. Ours caps
//!     line *and* literal at `MAX_LINE`, the same 1 000 000, and abandons the
//!     connection — the only safe move once a line is over budget.
//! 11. Bare LF: imaplib has no tolerance for it at all. `readline` reads to
//!     the `\n` byte, then `_get_line` (1323-1339) raises
//!     `abort('socket error: unterminated line: ...')` on anything that does
//!     not end in CRLF — seen when the fake server answered with bare LF. We
//!     accept bare LF everywhere; the divergence sits on `body_of`, which
//!     strips whichever terminator arrived.
//! 12. Dates: v1 formats SEARCH dates itself with
//!     `_IMAP_DATE_FMT = "%d-%b-%Y"` (`imap_handler.py:53`) against the C
//!     locale, i.e. zero-padded day, English month name — probed as
//!     `01-Dec-2026`. `imaplib.Time2Internaldate(datetime)` answers
//!     `"10-Dec-2026 17:22:33 +0100"`, which is the RFC 3501 `date-text`
//!     shape we parse in [`parse_internaldate`] — and the offset is applied,
//!     not ignored: that string is 16:22:33 UTC, epoch 1_796_919_753.
//!     `datetime.strptime` then validates every field against the calendar:
//!     `32-Dec-2026` and `00-Dec-2026` fail the format match, `30-Feb-2026`
//!     and `29-Feb-2025` raise `day … must be in range 1..28 for month 2`,
//!     `29-Feb-2024` answers 1_709_223_753, `25:22:33` and `09:60:33` fail the
//!     time match, and `09:00:60` raises `second must be in 0..59`. A date the
//!     server did not send is worse than no date, so all of that is enforced
//!     in [`parse_internaldate`] and nothing rolls over into the next month.
//! 13. `set_flags([uid], [b"\\Seen"])` (`imap_handler.py:549`) sends
//!     `UID STORE <id> FLAGS (\Seen)` — replace, not add, because IMAPClient
//!     defaults `silent=False`; `delete_messages([uid])` (`:544`) sends
//!     `UID STORE <id> +FLAGS (\Deleted)`; `expunge([uid])` (`:545`) sends
//!     `UID EXPUNGE <id>`, and `expunge()` with no ids sends plain `EXPUNGE`.
//! 14. `move`/`copy` (`imap_handler.py:561`/`:563`) send `UID MOVE`/`UID COPY`
//!     with the mailbox quoted. IMAPClient does not probe CAPABILITY — v1
//!     handles the missing MOVE with try/except at the call site
//!     (`:560-565`), falling back to copy + delete_messages + expunge. We
//!     probe `MOVE` once per connection and do the same three commands
//!     inside [`ImapClient::move_messages`], which is where the knowledge
//!     belongs.
//! 15. `list_folders()` sends `LIST "" "*"`; IMAPClient returns
//!     `(flags tuple of bytes, delimiter str, name str)` — probed types
//!     `(tuple, bytes, str)`. Inside a quoted string `A\\B` reads back as
//!     `A\B` (the `\` escapes the next character, including `"`), and a
//!     literal name — `* LIST (\Junk) "/" {7}` then `Foo\Bar`, seven octets — arrives
//!     verbatim with no escape processing.
//! 16. `append(drafts, msg.as_bytes(), flags=[b"\\Draft", b"\\Seen"])`
//!     (`imap_handler.py:468`) sends `APPEND "Drafts" (\Draft \Seen) {15}`,
//!     then the octets after the continuation. No INTERNALDATE argument: v1
//!     never passes IMAPClient's `msg_time`.
//! 17. imaplib's `login` quotes the *password* only, escaping `\` and `"`;
//!     probed with user `us er` and password `p"a\ss`, the command on the
//!     wire was `LOGIN us er "p\"a\\ss"` — the user goes out bare, unescaped,
//!     which breaks on a space. We always quote both, as IMAPClient does.
//! 18. Greeting and compliance (`imaplib.IMAP4._connect:255-262`): probed
//!     against a scripted server, a `* OK` greeting is accepted, `* PREAUTH`
//!     is accepted, and `* BYE no access` raises `imaplib.IMAP4.error` with
//!     that line as its message. `CAPABILITY` is then *always* sent, even when
//!     the greeting carried a `[CAPABILITY IMAP4rev1 ...]` code, which the
//!     probe showed being ignored; a CAPABILITY command with no `* CAPABILITY`
//!     answer raises `no CAPABILITY response from server`, and a capability
//!     list without `IMAP4rev1` raises `server not IMAP4 compliant`. We send
//!     the command too, read the greeting's code first only as a cheap hint,
//!     and refuse the connection with our own text for both cases.
//! 19. FETCH literals on the wire (`imapclient/response_lexer.py:122-130`,
//!     the comment that says why IMAPClient re-lexes imaplib's answer):
//!     "imaplib has poor handling of 'literals' - it both fails to remove the
//!     {size} marker, and fails to keep responses grouped into the same
//!     logical 'line'". So imaplib hands back `* 11 FETCH (UID 11 BODY[] {4`
//!     and `abcd)` as two records, and IMAPClient's lexer puts the pair back
//!     together. `Piece` is our version of that pairing, and
//!     [`read_untagged`] is why it exists: the `)` that closes a FETCH list
//!     arrives on the line *after* the literal.
//! 20. BYE and LOGOUT, read out of CPython 3.14.6's own `imaplib.py` —
//!     `_command_complete:1168-1186`, `_get_tagged_response:1290-1310`,
//!     `_check_bye:1081-1084`, `logout:739-749` (a live scripted run of this
//!     path hung the probe harness, so the reading is from the reference's
//!     source rather than from its output): for every command *except* LOGOUT
//!     an untagged `* BYE` poisons the connection — `untagged_responses['BYE']`
//!     is remembered and `_check_bye()` raises `IMAP4.abort` whose message is
//!     the BYE text alone, and the check runs between reads, so a BYE in the
//!     same burst aborts the command that is waiting. `LOGOUT` passes
//!     `expect_bye=true` — that is imaplib's own parameter, `imaplib.py:1290` —
//!     so the untagged `* BYE` *is* the answer and the tagged completion is not
//!     waited for. For a LOGOUT that answers something else the references
//!     disagree: imaplib's `logout()` (`imaplib.py:739-749`) raises on nothing,
//!     IMAPClient's `logout()` (`imapclient.py:539-544`) demands `typ == "BYE"`
//!     through `_check_resp`, and v1 swallows whatever either raises — all six
//!     of its `client.logout()` calls sit in a
//!     `try: ... except Exception: pass` (`capability.py:174, 286, 373, 511,
//!     562, 606`). The verdict is ours to take; it is recorded on the `logout`
//!     implementation below.
//! 21. The twelve `_ImapClient` signatures, read off the reference itself
//!     (`imap_handler.py:24-35`, quoted verbatim rather than paraphrased),
//!     because the trait is the port of that block and not a redesign of it:
//!     `login(user: str, password: str)`,
//!     `select_folder(folder: str, readonly: bool = False)`,
//!     `search(criteria: list[object]) -> list[int]`,
//!     `fetch(uids: list[int], data: list[bytes]) -> dict[int, dict[bytes,
//!     bytes]]`, `append(folder: str, msg: bytes, flags: list[bytes] = ...)`,
//!     `delete_messages(uids: list[int])`, `expunge(uids: list[int])`,
//!     `set_flags(uids: list[int], flags: list[bytes])`,
//!     `move(uids: list[int], folder: str)`,
//!     `copy(uids: list[int], folder: str)`,
//!     `list_folders() -> list[tuple[object, object, str]]`, `logout()`. Every
//!     name, arity and argument order is kept; `move` is the one forced
//!     rename (Rust keyword) and `list[bytes]`/`bytes` become `&[&str]` and
//!     `&[u8]`.
//! 22. FETCH literal trailers, probed by driving IMAPClient 4.3.0 over a
//!     scripted server in both shapes. Shape A, the RFC 3501 one — `{11}` CRLF,
//!     eleven octets, CRLF, `)` CRLF — makes imaplib's trailer read
//!     (`imaplib.py:1269`) swallow the CRLF that closes the literal as an
//!     *empty* record, so the `)` lands as a line of its own and
//!     `_get_response` (1195-1246) has no case for it:
//!     `IMAP4.abort("command: FETCH => unexpected response: b')'")`, which
//!     IMAPClient's `fetch()` propagates unchanged. Shape B — the octets
//!     followed straight by `)` CRLF — parses, and the answer is
//!     `{101: {b'SEQ': 5, b'FLAGS': (b'\\Seen',), b'BODY[]': b'From: a@b.c'}}`:
//!     literal bytes verbatim, `SEQ` kept beside the UID key (probe 7). We take
//!     both shapes — the `)` is gathered onto the FETCH list whichever line it
//!     lands on — so a conformant server is not rejected. That tolerance is a
//!     divergence, deliberate, and it lives in [`read_untagged`].
//! 23. Capability timing, from the same drive: imaplib asks for CAPABILITY at
//!     connect when the greeting carries no `[CAPABILITY ...]` code
//!     (`_get_capabilities`, `imaplib.py:1186-1192`, which raises
//!     `error('no CAPABILITY response from server')` on an empty answer), and
//!     IMAPClient's own cache is filled lazily by the first `has_capability`
//!     call inside `_raw_command` (`imapclient.py:1713`) — seen as a
//!     `CAPABILITY` command *after* `EXAMINE` and before the first
//!     `UID SEARCH`. We ask once, at connect, and also take the greeting's code
//!     and any `* OK [CAPABILITY ...]` a SELECT brings, because `MOVE` has to be
//!     known before [`ImapClient::move_messages`] can choose its verbs.
//! 24. imaplib's untagged grouping glues the sequence number to the flag list:
//!     for `* 3 FLAGS (\Seen \Answered \*)` it records
//!     `b'3 (\\Seen \\Answered \\*)'`, so IMAPClient's `select_folder` answer
//!     comes out as `{b'FLAGS': (b'(\\Seen', b'\\Answered', b'\\*'),
//!     b'READ-ONLY': [b''], b'EXISTS': 4, ...}` — a leading `(` inside the first
//!     flag. v1 throws every `select_folder` return value away
//!     (`imap_handler.py:288, 327, 401, 437, 543, 548, 552, 556, 568`), so this
//!     quirk is unobservable through v1; [`Mailbox`] keeps the flags as IMAP
//!     spells them.
//! 25. SEARCH criteria as IMAPClient 4.3.0 really renders them, driven with
//!     `PYTHONPATH=/private/tmp/imcp /opt/homebrew/bin/python3.14` (CPython
//!     3.14.6) by spying on `IMAPClient._raw_command_untagged`, so the argument
//!     list is read before the response is parsed. `["FROM", "plain@x.com"]`
//!     gives `[b'FROM', b'plain@x.com']` — bare, not quoted — while
//!     `["FROM", "a b@x.com"]` gives `[b'FROM', b'"a b@x.com"']`,
//!     `["FROM", ""]` gives `[b'FROM', b'""']`, `["SUBJECT", "Re: hi (fwd)"]`
//!     gives `SUBJECT "Re: hi (fwd)"`, `["SUBJECT", 'a"b']` gives
//!     `SUBJECT "a\\"b"`, `["SUBJECT", "a\\b"]` gives `SUBJECT "a\\\\b"`, and a
//!     single-word `["TEXT", "hi"]` gives bare `TEXT hi`. The rule is
//!     `_quoted.maybe` (`imapclient.py:1924-1940`): escape `\` then `"`, and quote
//!     only when the escaping changed the text, it holds a space, or it is empty.
//!     Dates are plain atoms (`SINCE 01-Dec-2026`), `UID 42:*` is two bare tokens,
//!     `UNANSWERED` stands alone, and everything is joined with single spaces:
//!     `UID SEARCH FROM a@b.c SUBJECT "Q4 report" TEXT invoice SINCE 01-Dec-2026
//!     UNANSWERED`. Two failures belong here rather than at the capability: a
//!     non-ASCII criterion raises `UnicodeEncodeError` out of
//!     `to_bytes(item, "us-ascii")` (`imapclient.py:1875,1899`) *before* any command
//!     is sent — v1's default charset is us-ascii, so `subject = "héllo"` never
//!     reaches a server — and a nested criteria list is parenthesised
//!     (`NOT (SUBJECT foo FLAGGED)`), which no v1 path builds because every
//!     criterion there is appended as two flat tokens by `list.extend`
//!     (`imap_handler.py:335-351`), never nested.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::{ClientConfig, ClientConnection, StreamOwned};

use super::mime_body::MailError;

/// v1's `_SEARCH_LIMIT = 10` (`imap_handler.py:54`), kept as the constant 3b
/// needs rather than applied here: in v1 it is a slice of the *newest* ten ids
/// — `uids[-_SEARCH_LIMIT:]` inside `search_email` (`imap_handler.py:361`) —
/// after the triage criteria are assembled, and v1's `_ImapClient.search`
/// itself (`imap_handler.py:24`) hands back every UID the server lists.
/// Applied in Rust that cap is a *tail* slice, `&ids[ids.len().saturating_sub(n)..]`;
/// `ids.truncate(n)` keeps the oldest and is the wrong direction — it drops the
/// newest hits and freezes `ingest`'s watermark forever. Nothing in this file
/// caps anything, so any note saying `imap_wire.rs` truncates the id list is
/// stale (it described the code as of `737012e4`, removed at `df4736ea`).
/// `ingest` (`:287-315`) then waters from that whole list, so a truncation at
/// the wire would drop UIDs and freeze the watermark. The read is bounded
/// anyway: no `* SEARCH` line survives `MAX_LINE` (probe 10).
pub const SEARCH_LIMIT: usize = 10;

/// The FETCH items v1 asks for, spelled as IMAP spells them: `_IMAP_FETCH_-
/// HEADER = b"RFC822.HEADER"` (`imap_handler.py:56`, used at `:293`, `:364`,
/// `:402`, `:438`), the bare `b"BODYSTRUCTURE"` at `:364` that
/// `_bodystructure_has_attachments` (`:122`) then reads, and the `b"RFC822"`
/// of `read_email` and `download_attachments` (`:402`, `:441`), which is the
/// whole message. There is no `BODY[]` anywhere in v1 — the body it wants is
/// always the whole `RFC822` — so this is the complete set 3b sends, and
/// [`ImapClient::fetch`] keys its answer by whichever of these it was handed.
pub const FETCH_HEADER: &str = "RFC822.HEADER";
/// See [`FETCH_HEADER`].
pub const FETCH_BODYSTRUCTURE: &str = "BODYSTRUCTURE";
/// See [`FETCH_HEADER`].
pub const FETCH_RFC822: &str = "RFC822";

/// imaplib's `_MAXLINE` (`probe 10`): past this a line is a broken server,
/// not a big response.
const MAX_LINE: usize = 1_000_000;

/// imaplib's `Int2AP` range: the four letters that prefix every tag.
const TAG_MIN: u32 = 4096;
const TAG_MAX: u32 = 65535;

/// The ports `imapclient.IMAPClient` falls back to (probe 2). Only reachable
/// when the caller passes 0: v1's provider table always names one
/// (`providers.py:46-56` gives 993 for every built-in IMAP endpoint).
const IMAP_PORT: u16 = 143;
const IMAPS_PORT: u16 = 993;

/// One IMAP search criterion, the token pair v1 builds at
/// `imap_handler.py:290`/`:360` (`probe 6`). Dates are epoch seconds so
/// nothing upstream can smuggle an arbitrary criterion string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
    /// `["UID", "<first>:<last>"]`; `last: None` is the open-ended `*` v1
    /// uses for the watermark window.
    UidRange { first: i64, last: Option<i64> },
    /// `["SINCE", "<date>"]` — whole days, server-local.
    Since(i64),
    /// `["BEFORE", "<date>"]`, the mirror criterion v1 does not use yet.
    /// v1 does use it for `date_to` once the capability stage carries that
    /// parameter (`imap_handler.py:347-349`).
    Before(i64),
    /// `["FROM", "<address>"]` — v1's `sender` criterion
    /// (`imap_handler.py:335-336`). The address goes out bare when it is a legal
    /// atom and quoted when it is not: IMAPClient answers `FROM plain@x.com` for
    /// one and `FROM "a b@x.com"` for the other (wire probe 25), so this arm is
    /// not `FROM "<address>"`.
    From(String),
    /// `["SUBJECT", "<text>"]` — v1's `subject` criterion (`:337-338`), quoted by
    /// the same rule as [`Search::From`]: `SUBJECT Q4` for a single word,
    /// `SUBJECT "Q4 report"` for a phrase (wire probe 25).
    Subject(String),
    /// The bare `UNANSWERED` key — v1's `unanswered` criterion (`:350-351`).
    /// It carries no payload, which is why it is a unit arm and not a flag.
    Unanswered,
    /// Free text inside a quoted SEARCH string — the only arm whose payload
    /// reaches the wire quoted, so it is escaped like a quoted string.
    Text(String),
    /// `ALL`, the criterion behind a no-filter listing.
    All,
}

impl Search {
    /// The criterion as IMAP wants it, in the token order of probe 6.
    pub fn to_imap(&self) -> String {
        match self {
            Search::UidRange { first, last } => match last {
                Some(last) => format!("UID {first}:{last}"),
                None => format!("UID {first}:*"),
            },
            Search::Since(epoch) => format!("SINCE {}", imap_date(*epoch)),
            Search::Before(epoch) => format!("BEFORE {}", imap_date(*epoch)),
            Search::From(address) => format!("FROM {}", criterion_token(address)),
            Search::Subject(subject) => format!("SUBJECT {}", criterion_token(subject)),
            Search::Unanswered => "UNANSWERED".to_string(),
            Search::Text(text) => format!("TEXT {}", quote(text)),
            Search::All => "ALL".to_string(),
        }
    }
}

/// IMAPClient's `_quoted.maybe` (`imapclient.py:1924-1940`, wire probe 25), which
/// is what every SEARCH token v1 sends passes through: escape `\\` first, then
/// `\"`, and quote **only** when the escaping changed the text, when it holds a
/// space, or when it is empty. A plain address, a plain keyword and a
/// `%d-%b-%Y` date therefore reach the wire unquoted, and the port must not wrap
/// them or it is no longer sending what v1 sends.
///
/// `Search::Text` predates this helper and always quotes. That is a narrower
/// difference — a server reads `TEXT invoice` and `TEXT "invoice"` alike — and it
/// is recorded as a divergence rather than changed here, because 3a's tests pin
/// the existing rendering.
fn criterion_token(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    let needs_quotes = escaped != text || text.contains(' ') || text.is_empty();
    if needs_quotes {
        format!("\"{escaped}\"")
    } else {
        text.to_string()
    }
}

/// What `SELECT`/`EXAMINE` told us about the mailbox — the fields
/// IMAPClient collects in `_process_select_response` (`imapclient.py:841`)
/// and the ones `:14` of the plan needs: `readonly` decides whether STORE is
/// legal, `uidnext` is where a watermark would resume.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mailbox {
    pub name: String,
    pub exists: i64,
    pub recent: i64,
    pub uidnext: Option<i64>,
    pub uidvalidity: Option<i64>,
    pub flags: Vec<String>,
    pub permanent_flags: Option<Vec<String>>,
    pub readonly: bool,
}

/// One `LIST` entry — v1's `list_folders()` tuple
/// (`imap_handler.py:35`, `probe 15`); `name` is decoded, unescaped bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub flags: Vec<String>,
    pub delimiter: Option<String>,
    pub name: String,
}

/// One FETCH item value: literal octets, or an atom / quoted string from the
/// parenthesised list (`probe 8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchValue {
    /// A `{N}` literal — message bytes, header bytes.
    Bytes(Vec<u8>),
    /// An atom or quoted string — `FLAGS (...)`, `UID 41`, `INTERNALDATE "..."`
    /// reach here as their wire text.
    Atom(String),
}

impl FetchValue {
    /// The value as bytes, whatever its shape on the wire.
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            FetchValue::Bytes(bytes) => bytes,
            FetchValue::Atom(text) => text.as_bytes(),
        }
    }

    /// The value as text, for the atom-shaped items.
    pub fn as_text(&self) -> String {
        match self {
            FetchValue::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            FetchValue::Atom(text) => text.clone(),
        }
    }
}

/// One `* <n> FETCH (...)` response. Keyed by UID in [`ImapClient::fetch`],
/// exactly as IMAPClient keys it when the response carries a `UID` item
/// (`probe 7`); `seq` is kept because it is the number the untagged line
/// carries and 3b needs it for nothing, so it is only ever useful for a
/// message that has no UID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchResult {
    pub seq: i64,
    pub uid: Option<i64>,
    pub items: BTreeMap<String, FetchValue>,
}

impl FetchResult {
    /// Raw bytes of one item, by the name it was asked for.
    pub fn item(&self, name: &str) -> Option<&[u8]> {
        self.items.get(name).map(FetchValue::as_bytes)
    }

    /// The `FLAGS` of the message, `\Seen` and friends without their parens.
    pub fn flags(&self) -> Vec<String> {
        self.items
            .get("FLAGS")
            .map(|value| parse_flag_list(&value.as_text()))
            .unwrap_or_default()
    }

    /// `INTERNALDATE` as epoch seconds UTC. v1 never reads this item — its
    /// ingest sorts on the UID watermark (`imap_handler.py:299-306`) and its
    /// dates come from the headers — so the accessor exists for 3b's listing,
    /// which is where a server-side date is worth having at all.
    pub fn internaldate(&self) -> Option<i64> {
        self.items
            .get("INTERNALDATE")
            .and_then(|value| parse_internaldate(&value.as_text()))
    }
}

/// The twelve methods of v1's `_ImapClient` protocol
/// (`imap_handler.py:24-35`), one each, in v1's order and argument order.
/// Trait methods, not a tagged enum: the point of the protocol is that 3b
/// can hold *a client* without caring what it is backed by, and the fake
/// server tests below are the second implementation of that idea.
///
/// Divergences from the Python signature, both forced:
/// - `move_messages` for v1's `move` (`:33`) — `move` is a Rust keyword;
/// - arguments are borrowed slices/`&str` where v1 names `list[bytes]` and
///   `str`, and the flags v1 passes as `b"\\Seen"` are plain `str`.
///
/// `login` is part of the trait because v1's `open_client` calls it as part
/// of opening (`imap_handler.py:275`); the trait is the client's whole
/// lifetime, and the 3b seam that holds it authenticates before it fetches.
pub trait ImapClient: Send + Sync {
    /// v1 `login(user, password)` — `imap_handler.py:275`.
    fn login(&mut self, user: &str, password: &str) -> Result<(), MailError>;
    /// v1 `select_folder(folder, readonly=False)` — `imap_handler.py:288`.
    fn select_folder(&mut self, folder: &str, readonly: bool) -> Result<Mailbox, MailError>;
    /// v1 `search(criteria) -> list[int]` — `imap_handler.py:290`. Every id the
    /// server lists, across every `* SEARCH` line, in the order the server
    /// listed them (ascending UID in practice, pinned by the fake-server test).
    /// Nothing is capped here: v1's `_SEARCH_LIMIT` slice is a `search_email`
    /// concern (`imap_handler.py:361`), not part of this Protocol method, and a
    /// caller that wants the newest `n` takes them off the *end* — see
    /// [`SEARCH_LIMIT`] for why a head slice loses mail.
    fn search(&mut self, criteria: &[Search]) -> Result<Vec<i64>, MailError>;
    /// v1 `fetch(uids, data)` — `imap_handler.py:293`. `data` are item names
    /// as IMAP spells them (`RFC822.HEADER`, `RFC822`, `BODYSTRUCTURE`,
    /// `BODY[]`, `ENVELOPE`), keyed back by that same name inside each
    /// [`FetchResult`]. The outer map is keyed by UID and therefore ordered
    /// ascending, so the newest message is the last entry
    /// (`.values().next_back()`), never the first.
    fn fetch(
        &mut self,
        uids: &[i64],
        data: &[&str],
    ) -> Result<BTreeMap<i64, FetchResult>, MailError>;
    /// v1 `append(folder, msg, flags)` — `imap_handler.py:468`.
    fn append(&mut self, folder: &str, msg: &[u8], flags: &[&str]) -> Result<(), MailError>;
    /// v1 `delete_messages(uids)` — `imap_handler.py:544`.
    fn delete_messages(&mut self, uids: &[i64]) -> Result<(), MailError>;
    /// v1 `expunge(uids)` — `imap_handler.py:545`.
    fn expunge(&mut self, uids: &[i64]) -> Result<(), MailError>;
    /// v1 `set_flags(uids, flags)` — `imap_handler.py:549`: replace, not add.
    fn set_flags(&mut self, uids: &[i64], flags: &[&str]) -> Result<(), MailError>;
    /// v1 `move(uids, folder)` — `imap_handler.py:561`, with the fallback of
    /// `:562-565` moved inside (probe 14).
    fn move_messages(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError>;
    /// v1 `copy(uids, folder)` — `imap_handler.py:563`.
    fn copy(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError>;
    /// v1 `list_folders()` — `imap_handler.py:68`, what `_find_folder` and
    /// friends (`:57-88`) then read.
    fn list_folders(&mut self) -> Result<Vec<Folder>, MailError>;
    /// v1 `logout()` — the LOGOUT the context manager issues on exit.
    fn logout(&mut self) -> Result<(), MailError>;
}

// ---------------------------------------------------------------------------
// The response grammar, in pieces
// ---------------------------------------------------------------------------

/// One unit of an untagged response: a line, or the raw octets that a `{N}`
/// at the end of a line announced (probe 9). Keeping a literal as its own
/// piece is what lets a `)` that arrives *after* a literal still belong to
/// the same `FETCH (...)` list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Line(String),
    Literal(Vec<u8>),
}

impl Piece {
    fn line(&self) -> Option<&str> {
        match self {
            Piece::Line(text) => Some(text),
            Piece::Literal(_) => None,
        }
    }
}

/// Strip the line terminator. CRLF is the terminator the RFC demands and the
/// one CPython insists on for a completion (probe 11: imaplib aborts with
/// `socket error: unterminated line` on a bare LF); a server that sends bare
/// LF is tolerated here instead of killed, which is the one place this port
/// is deliberately more forgiving than the reference.
fn body_of(line: &str) -> &str {
    let without_lf = match line.strip_suffix('\n') {
        Some(rest) => rest,
        None => line,
    };
    match without_lf.strip_suffix('\r') {
        Some(rest) => rest,
        None => without_lf,
    }
}

/// What one line tells the reader: how much the parenthesis depth moves, and
/// whether the line ends in a `{N}` marker whose octets follow immediately.
/// Parentheses inside a quoted string do not count — `LIST` names carry them
/// — and `\` escapes inside the quoted string exactly as probe 15 observed.
fn line_shape(line: &str) -> (i32, Option<usize>) {
    let mut depth = 0i32;
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    (depth, literal_marker(line))
}

/// The `{N}` that ends a line, found the way imaplib finds it: the last
/// whitespace-separated field of the line (`imaplib.IMAP4._get_line` tests
/// `nl[-1][-1:] == b\'}\'` and then takes `int(nl[-1][1:])`, probe 9). The
/// `* 11 FETCH (UID 11 BODY[] {19}` case is the whole point — a marker in the
/// middle of a line is not a marker. A trailing field that ends in `}` without
/// being a number is no marker either, where imaplib raises ValueError.
fn literal_marker(line: &str) -> Option<usize> {
    let field = line.split_whitespace().last()?;
    let inner = field.strip_prefix('{')?.strip_suffix('}')?;
    if inner.is_empty() || !inner.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    inner.parse::<usize>().ok()
}

/// The bracketed response code of a `resp-text`: `[READ-ONLY]`,
/// `[UIDVALIDITY 3857529045]`, `[PERMANENTFLAGS (\\Deleted \\*)]`. RFC 3501
/// lets the parameters run to the closing `]`, and nothing in the grammar
/// puts a `]` inside them, so the first `]` closes it.
fn response_code(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inside = &rest[..end];
    let head = match inside.find([' ', '\t']) {
        Some(at) => at,
        None => inside.len(),
    };
    Some((&inside[..head], inside[head..].trim_start()))
}

/// How a tagged command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Ok,
    No,
    Bad,
    /// `<tag> BYE ...`, which imaplib's `tagre` accepts as a completion type.
    /// It is the normal answer to LOGOUT and a breach for anything else
    /// (probe 20).
    Bye,
}

/// `<tag> OK|NO|BAD [response-code] text` — probe 3 for the tag grammar and
/// probe 12 for the codes v1's servers actually send.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Completion {
    status: Status,
    code: Option<(String, String)>,
    text: String,
}

impl Completion {
    /// The `[CODE] text` a server sent, which is what v1 ends up printing in
    /// `{"error": ...}`.
    fn rendered(&self) -> String {
        match &self.code {
            Some((code, params)) if !params.is_empty() => {
                format!("[{code} {params}] {}", self.text)
            }
            Some((code, _)) => format!("[{code}] {}", self.text),
            None => self.text.clone(),
        }
    }

    /// OK travels; NO and BAD become the error v1 would have caught. The text
    /// is IMAPClient's own shape, `"<verb> failed: <text>"`
    /// (`imapclient.py:1672` `_check_resp`), because that is what 3b renders.
    fn checked(self, verb: &str) -> Result<Self, MailError> {
        match self.status {
            Status::Ok => Ok(self),
            Status::No | Status::Bad | Status::Bye => {
                Err(MailError::Io(format!("{verb} failed: {}", self.rendered())))
            }
        }
    }
}

/// Parse a completion for `tag`. A line carrying a different tag is not this
/// command's completion: imaplib matches with `tagre` (probe 3) and ignores
/// anything else, which is how a late reply to an earlier command gets
/// skipped rather than mistaken for an answer.
fn parse_completion(tag: &str, line: &str) -> Option<Completion> {
    let (seen, rest) = line.split_once(' ')?;
    if seen != tag {
        return None;
    }
    let (word, text) = match rest.split_once(' ') {
        Some((word, text)) => (word, text),
        None => (rest, ""),
    };
    let status = match word {
        "OK" => Status::Ok,
        "NO" => Status::No,
        "BAD" => Status::Bad,
        "BYE" => Status::Bye,
        _ => return None,
    };
    let code = response_code(text).map(|(code, params)| (code.to_string(), params.to_string()));
    let text = match &code {
        Some(_) => match text.find(']') {
            Some(end) => text[end + 1..].trim_start().to_string(),
            None => String::new(),
        },
        None => text.to_string(),
    };
    Some(Completion { status, code, text })
}

/// `* <n> FETCH ` — the prefix of every FETCH response, leaving the
/// parenthesised item list, which may be split across pieces (probe 7).
fn fetch_head(line: &str) -> Option<(i64, &str)> {
    let rest = line.strip_prefix("* ")?;
    let (number, rest) = rest.split_once(' ')?;
    let seq = number.parse::<i64>().ok()?;
    let items = rest.strip_prefix("FETCH")?.trim_start();
    Some((seq, items))
}

/// Everything a command got back: its completion, plus every untagged
/// response that arrived while waiting for it, each kept as its pieces.
struct Reply {
    completion: Completion,
    untagged: Vec<Vec<Piece>>,
}

impl Reply {
    /// The untagged responses whose first line starts with `marker` — how a
    /// caller picks its own out of the stream (`"* SEARCH"`, `"* LIST"`,
    /// `"* CAPABILITY"`). FETCH is the exception, matched by [`Reply::fetches`]
    /// because its marker carries a number.
    fn with_prefix(&self, marker: &str) -> Vec<&[Piece]> {
        self.untagged
            .iter()
            .filter(|pieces| {
                pieces
                    .first()
                    .and_then(Piece::line)
                    .is_some_and(|line| line.starts_with(marker))
            })
            .map(Vec::as_slice)
            .collect()
    }

    /// The same gate as [`Completion::checked`], keeping the untagged
    /// responses: a NO still carries whatever the server managed to send before
    /// it failed, and 3b logs it.
    fn checked(self, verb: &str) -> Result<Self, MailError> {
        let completion = self.completion.checked(verb)?;
        Ok(Self {
            completion,
            untagged: self.untagged,
        })
    }

    /// `* <n> FETCH (...)`.
    fn fetches(&self) -> Vec<&[Piece]> {
        self.untagged
            .iter()
            .filter(|pieces| {
                pieces
                    .first()
                    .and_then(Piece::line)
                    .is_some_and(|line| fetch_head(line).is_some())
            })
            .map(Vec::as_slice)
            .collect()
    }
}

/// A transport or protocol fault, in the one shape v1 has for them: the
/// caller catches `Exception` and prints `str(exc)` (`imap_handler.py:277`,
/// `:313`, `:343`, `:413`, `:453`, `:470`, `:569`). `MailError::Io` carries it
/// because v1 does not distinguish the kinds at all and the Display *is* the
/// payload 3b renders; a stalled server is singled out because
/// `str(socket.timeout())` prints nothing, and silence cannot be ported.
fn transport_error(what: &str, error: &std::io::Error, timeout: Duration) -> MailError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
            MailError::Io(format!("{what}: no answer within {}s", timeout.as_secs()))
        }
        _ => MailError::Io(format!("{what}: {error}")),
    }
}

/// The two transports v1 picks with `ssl=tls` (`imap_handler.py:274`). Every
/// `match` on this type asks about the *transport shape*; nothing about a
/// message kind is ever decided here.
///
/// The plaintext variant carries a `BufReader`: a TLS stream already buffers —
/// rustls defragments whole records before handing bytes up, and
/// `StreamOwned::fill_buf` reads from that — while a bare `TcpStream` costs one
/// `read()` syscall per byte. IMAP answers with many short lines, so the two
/// variants are made to behave alike rather than the parser being told to care.
/// Both arms implement `BufRead` and `Write`, which is why `reader()` and
/// `writer()` can hand out trait objects and no arm ever looks at what a
/// response *is*.
enum Wire {
    Plain(BufReader<TcpStream>),
    // Boxed: a `StreamOwned` carries the whole `ClientConnection` state machine,
    // which is ~1 KB against a 12-byte socket. One allocation per connection,
    // and every arm stays the same size.
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Wire {
    fn reader(&mut self) -> &mut dyn BufRead {
        match self {
            Wire::Plain(socket) => socket,
            Wire::Tls(stream) => stream,
        }
    }

    fn writer(&mut self) -> &mut dyn Write {
        match self {
            // The reader side of `Wire::Plain` buffers; writes go straight to
            // the socket, because `BufReader` has no write-through and a
            // buffered command would wait on a flush that never comes.
            Wire::Plain(buffer) => buffer.get_mut(),
            Wire::Tls(stream) => stream,
        }
    }

    /// probe 4: one socket timeout, applied in both directions; nodelay
    /// because IMAP commands are small and a turn waits on the answer.
    fn set_timeouts(&mut self, timeout: Duration) -> Result<(), MailError> {
        let socket = match self {
            Wire::Plain(buffer) => buffer.get_ref(),
            Wire::Tls(stream) => stream.get_ref(),
        };
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|error| transport_error("IMAP socket", &error, timeout))?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|error| transport_error("IMAP socket", &error, timeout))?;
        socket
            .set_nodelay(true)
            .map_err(|error| transport_error("IMAP socket", &error, timeout))?;
        Ok(())
    }
}

/// imaplib's `Int2AP` (probe 3): four letters taken four bits at a time from
/// shifts `12, 8, 4, 0`, most significant first, `A` for zero. Probed against
/// CPython: `4096 → BAAA`, `5000 → BDII`, `65535 → PPPP`. Copied digit for
/// digit — the seed range is the whole 16-bit space, so every one of the
/// 65536 four-letter prefixes is reachable, exactly as in imaplib.
fn int2ap(number: u32) -> String {
    [12u32, 8, 4, 0]
        .iter()
        .map(|shift| char::from(b'A' + ((number >> shift) & 0x0F) as u8))
        .collect()
}

/// imaplib seeds that from `random.randint(4096, 65535)`. std has no RNG and
/// this crate has no CSPRNG dependency yet, so — exactly as
/// `capabilities/telegram/mod.rs:506-520` does for v1's `secrets.randbelow` —
/// the number comes from the clock and a process counter hashed through
/// SHA-256, with the same open row 37 of `rust/plan/agent-style-forks.md`
/// asking for the real thing. A tag prefix has to be unique on the connection
/// and not trivially guessable; the boundary that matters is TLS, not the tag.
fn tag_seed() -> u32 {
    use sha2::Digest as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nonce = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let mut hasher = sha2::Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(nonce.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = hasher.finalize();
    let wide = u64::from(digest[0]) << 8 | u64::from(digest[1]);
    TAG_MIN + (wide % u64::from(TAG_MAX - TAG_MIN + 1)) as u32
}

// ---------------------------------------------------------------------------
// Dates, quoting and id lists — the leaf grammar
// ---------------------------------------------------------------------------

/// The `%b` month names, English, as the C locale v1 runs under answers them
/// (probe 12).
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// v1's `strftime(_IMAP_DATE_FMT)` (`imap_handler.py:53`, used at `:291`):
/// `%d-%b-%Y`, zero-padded day, English month, e.g. `01-Dec-2026` (probe 12).
/// Epoch seconds are read as UTC because v1's `utc_now()` is UTC-aware when it
/// formats. SEARCH dates are whole days, so the time of day is dropped exactly
/// as `%d-%b-%Y` drops it.
pub fn imap_date(epoch: i64) -> String {
    let (year, month, day) = civil_from_days(epoch.div_euclid(86_400));
    let name = MONTHS[usize::try_from(month - 1).unwrap_or(0)];
    format!("{day:02}-{name}-{year:04}")
}

/// An RFC 3501 `date-text` — `"01-Jan-2020 10:11:12 +0100"`, the shape
/// `imaplib.Time2Internaldate` produces (probe 12) — as epoch seconds UTC.
/// `None` is a server that sent something that is not a date; v1 never reads
/// `INTERNALDATE`, so this is for 3b's sorting, not for the protocol path.
pub fn parse_internaldate(text: &str) -> Option<i64> {
    let cleaned = text.trim().trim_matches('"');
    let mut parts = cleaned.split_whitespace();
    let (date, clock, offset) = (
        parts.next()?,
        parts.next()?,
        parts.next().unwrap_or("+0000"),
    );
    let mut fields = date.split('-');
    let (day, month, year) = (fields.next()?, fields.next()?, fields.next()?);
    // The field shapes RFC 3501 demands: two digits of day, three letters of
    // month, four of year. CPython's `strptime` regex is just as strict.
    if day.len() != 2
        || year.len() != 4
        || !day.bytes().all(|byte| byte.is_ascii_digit())
        || !year.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let month = MONTHS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(month))?;
    let day = day.parse::<u32>().ok()?;
    let year = year.parse::<i64>().ok()?;
    let month = u32::try_from(month + 1).ok()?;
    let mut hours = clock.split(':');
    let (hour, minute, second) = (
        hours.next()?.parse::<u32>().ok()?,
        hours.next()?.parse::<u32>().ok()?,
        hours.next().unwrap_or("00").parse::<u32>().ok()?,
    );
    // CPython validates every field against the calendar before it believes
    // the date: `32-Dec-2026` and `30-Feb-2026` are a ValueError (day out of
    // range for the month), `25:22:33` and `09:60:33` do not match the time
    // regex, and `09:00:60` is `second must be in 0..59`. Rollover into the
    // next month would invent a date the server never sent, so the range check
    // is the whole answer.
    if day == 0 || day > days_in_month(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let sign = match offset.as_bytes().first() {
        Some(b'-') => -1i64,
        _ => 1i64,
    };
    let digits: String = offset.chars().skip(1).collect();
    let (offset_hours, offset_minutes) = match (digits.get(..2), digits.get(2..)) {
        (Some(hours), Some(minutes)) => (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?),
        _ => return None,
    };
    let local = days_from_civil(year, month, day) * 86_400
        + i64::from(hour) * 3_600
        + i64::from(minute) * 60
        + i64::from(second);
    Some(local - sign * (offset_hours * 3_600 + offset_minutes * 60))
}

/// v1's `_imap_date` (`imap_handler.py:83-88`) answered in epoch seconds, which is the
/// shape [`Search::Since`] and [`Search::Before`] carry. Both of its arms are read, and
/// they agree on the day: a value whose first ten characters are `%Y-%m-%d` (Python's
/// slice is over code points, and `strptime` demands its own field shapes — probe 1,
/// probe 4), and a value that is already the `%d-%b-%Y` token [`imap_date`] writes,
/// which is the token v1's untouched arm hands the server when a caller types one.
///
/// `None` is a value that is not a date at all. v1 sends it verbatim and takes the
/// server's `BAD`, which reaches the caller as `{"error": ...}` (`imap_handler.py:386`);
/// this layer answers it one step earlier, because [`Search`] deliberately has no arm
/// for an arbitrary string in a date position — that is what keeps a caller's text from
/// becoming a criterion (`imap_handler.py:343-349` is the only place a raw string ever
/// reached a `SINCE`).
pub fn date_epoch(value: &str) -> Option<i64> {
    let head: String = value.chars().take(10).collect();
    let (year, month, day) = iso_day(&head).or_else(|| imap_day(value))?;
    if year < 1 || month < 1 || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400)
}

/// CPython's `strptime(text, "%Y-%m-%d")`, regex and all (`_strptime.py` builds `%Y`
/// as exactly four digits, `%m` as `1[0-2]|0[1-9]|[1-9]` and `%d` as
/// `3[01]|[12]\d|0[1-9]|[1-9]| [1-9]`, and the whole format has to match to the end of
/// the slice). Range-checking the numbers rather than matching those alternations is the
/// same decision — `2026-13-01`, `2026-00-10`, `2026-12-00`, `2026-12-32` and
/// `2026-12-1x` all fail either way (probe 4) — except for a leading space, which only
/// `%d` allows, so only `day` is stripped.
fn iso_day(text: &str) -> Option<(i64, u32, u32)> {
    let (year, rest) = text.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let year = i64::from(digits(year, 4, 4, false)?);
    let month = digits(month, 1, 2, false)?;
    let day = digits(day, 1, 2, true)?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month, day))
}

/// RFC 3501's `date` — `day "-" month "-" year`, the form `imap_date` renders and the
/// form a server reads after `SINCE`, with a case-insensitive month name (probe 4).
fn imap_day(text: &str) -> Option<(i64, u32, u32)> {
    let (day, rest) = text.split_once('-')?;
    let (month, year) = rest.split_once('-')?;
    let day = digits(day, 1, 2, false)?;
    let year = i64::from(digits(year, 4, 4, false)?);
    let month = MONTHS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(month))
        .and_then(|index| u32::try_from(index + 1).ok())?;
    Some((year, month, day))
}

/// One numeric field of a date: between `shortest` and `longest` ASCII digits, with the
/// space `%d`'s alternation allows. A field that is any longer, or carries anything else
/// — `_`, `x`, an Arabic-Indic digit — is not a date, which is v1's `ValueError` arm
/// (probe 4) and the divergence recorded for non-ASCII digits at [`crate::capabilities::mail::imap_session`].
fn digits(text: &str, shortest: usize, longest: usize, allow_space: bool) -> Option<u32> {
    let text = if allow_space {
        text.strip_prefix(' ').unwrap_or(text)
    } else {
        text
    };
    let width = text.len();
    if width < shortest || width > longest || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>().ok()
}

/// The length of a month in the proleptic Gregorian calendar, leap year
/// included — the range CPython's `strptime` checks `day` against, and the one
/// piece of calendar knowledge `parse_internaldate` needs beyond Hinnant's
/// day arithmetic.
fn days_in_month(year: i64, month: u32) -> u32 {
    const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    // `month` is a `MONTHS` position plus one, so 1..=12 by construction; the
    // fallbacks only keep the function total instead of unwinding.
    let index = usize::try_from(month).unwrap_or(0).saturating_sub(1);
    let days = LENGTHS.get(index).copied().unwrap_or(31);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    if index == 1 && leap { 29 } else { days }
}

/// Days since the epoch for a proleptic Gregorian date — Howard Hinnant's
/// `days_from_civil`, the same arithmetic Python's `datetime.toordinal()`
/// encodes, with no calendar crate to borrow it from.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let year_of_era = (shifted - era * 400) as u64;
    let month_prime = u64::from(if month > 2 { month - 3 } else { month + 9 });
    let day_of_year = (153 * month_prime + 2) / 5 + u64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era as i64 - 719_468
}

/// The inverse, Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// A quoted string as imaplib writes one: `"` and `\` escaped, everything else
/// verbatim (probe 17). Mailbox names and SEARCH text both go through it;
/// imaplib quotes only some of its arguments, the divergence recorded on
/// [`ImapConnection::login`].
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        if ch == '"' || ch == '\\' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// Read a quoted string the way IMAPClient's response lexer does it: `\\` and
/// `\"` collapse, any other escape keeps its backslash (probe 15 — the wire
/// `A\\B` reads back as `A\B`).
fn unquote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some(next @ ('"' | '\\')) => out.push(next),
            Some(next) => {
                out.push('\\');
                out.push(next);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `(\\Seen \\Answered)` → the flag names. imaplib's `ParseFlags` needs the
/// `FLAGS ` prefix to do this at all — `ParseFlags(b'(\\Seen \\Answered)')`
/// answers `()` while `ParseFlags(b'FLAGS (\\Seen \\Answered)')` answers the
/// tuple — so the prefix is optional here rather than required.
pub fn parse_flag_list(text: &str) -> Vec<String> {
    text.trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// `* SEARCH 1 2 3` → the ids. A non-numeric token is an error, not a skip:
/// IMAPClient does `int(uid) for uid in data[0].split()`
/// (`imapclient.py:1180`), so CPython raises `ValueError` and v1 turns that
/// into `{"error": ...}`. Quietly dropping the rest of the list would be worse
/// than the reference.
fn parse_search_ids(text: &str) -> Result<Vec<i64>, MailError> {
    let mut ids = Vec::new();
    for token in text.split_whitespace() {
        match token.parse::<i64>() {
            Ok(id) => ids.push(id),
            Err(_) => {
                return Err(MailError::Io(format!(
                    "SEARCH failed: the server sent a non-numeric id {token:?}"
                )));
            }
        }
    }
    Ok(ids)
}

/// The message-set IMAP wants for a list of UIDs: comma-separated, sorted and
/// de-duplicated, as IMAPClient's `join_message_ids` does (`imapclient.py:1748`)
/// — v1 hands over `list[int]` and IMAPClient `set()`s them before joining.
fn message_set(uids: &[i64]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted
        .iter()
        .map(i64::to_string)
        .collect::<Vec<String>>()
        .join(",")
}

// ---------------------------------------------------------------------------
// Tokeniser and the untagged parsers
// ---------------------------------------------------------------------------

/// One token of an untagged response.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Open,
    Close,
    Atom(String),
    Quoted(String),
    Literal(Vec<u8>),
}

impl Tok {
    /// The token's text, whatever shape it arrived in — a literal becomes its
    /// lossy text, which is only ever asked for by a parser that is already
    /// reading text.
    fn text(&self) -> String {
        match self {
            Tok::Atom(text) | Tok::Quoted(text) => text.clone(),
            Tok::Literal(octets) => String::from_utf8_lossy(octets).into_owned(),
            Tok::Open => "(".to_string(),
            Tok::Close => ")".to_string(),
        }
    }
}

/// Cut an untagged response into tokens, across the line breaks a literal
/// forces. A `{N}` at the end of a line takes the next piece's octets as its
/// value (probe 9). An atom runs to whitespace, a parenthesis, a quote or a
/// literal marker, except that a `[` section — `BODY[HEADER.FIELDS (SUBJECT)`,
/// `BODY[]` — runs to its matching `]` with the spaces and parentheses inside
/// it, because the item names v1 asks for (`RFC822.HEADER`, `BODYSTRUCTURE`,
/// `BODY[]`) are atoms in that sense and IMAPClient's lexer keeps a section
/// spec together.
fn tokens(pieces: &[Piece]) -> Result<Vec<Tok>, MailError> {
    let mut out: Vec<Tok> = Vec::new();
    let mut index = 0usize;
    while index < pieces.len() {
        let text = match &pieces[index] {
            Piece::Line(text) => text.clone(),
            Piece::Literal(octets) => {
                // A literal whose line we never saw: the octets themselves are
                // still a value, and dropping them would lose message bytes.
                out.push(Tok::Literal(octets.clone()));
                index += 1;
                continue;
            }
        };
        index += 1;
        let bytes = text.as_bytes();
        let mut at = 0usize;
        while at < bytes.len() {
            if bytes[at] == b'{' && literal_marker(&text[at..]).is_some() {
                at = text.len();
                continue;
            }
            match bytes[at] {
                b' ' | b'\t' | b'\r' | b'\n' => at += 1,
                b'(' => {
                    out.push(Tok::Open);
                    at += 1;
                }
                b')' => {
                    out.push(Tok::Close);
                    at += 1;
                }
                b'"' => {
                    let mut end = at + 1;
                    while end < bytes.len() {
                        match bytes[end] {
                            b'\\' => end += 2,
                            b'"' => break,
                            _ => end += 1,
                        }
                    }
                    let inner = text
                        .get(at + 1..end)
                        .or_else(|| text.get(at + 1..))
                        .unwrap_or("");
                    out.push(Tok::Quoted(unquote(inner)));
                    at = end + 1;
                }
                _ => {
                    let start = at;
                    let mut end = at;
                    while end < bytes.len() {
                        match bytes[end] {
                            b' ' | b'\t' | b'\r' | b'\n' | b'(' | b')' | b'"' => break,
                            b'{' if literal_marker(&text[end..]).is_some() => break,
                            b'[' => {
                                end += 1;
                                while end < bytes.len() && bytes[end] != b']' {
                                    end += 1;
                                }
                                if end < bytes.len() {
                                    end += 1;
                                }
                            }
                            _ => end += 1,
                        }
                    }
                    if let Some(atom) = text.get(start..end)
                        && !atom.is_empty()
                    {
                        out.push(Tok::Atom(atom.to_string()));
                    }
                    at = end;
                }
            }
        }
        if literal_marker(&text).is_some()
            && let Some(Piece::Literal(octets)) = pieces.get(index)
        {
            out.push(Tok::Literal(octets.clone()));
            index += 1;
        }
    }
    Ok(out)
}

/// The value half of a FETCH item: literal octets, an atom, a quoted string,
/// or a parenthesised group rendered back in its wire form — `(\\Seen \\Seen)`
/// for FLAGS, which [`parse_flag_list`] then reads. Groups are kept as text
/// rather than as a tree because every group FETCH can put in an item v1 asks
/// for is a flag list or a body structure, and 3c reads the latter from the
/// raw bytes anyway.
fn value_at(tokens: &[Tok], at: usize) -> Result<(FetchValue, usize), MailError> {
    match tokens.get(at) {
        Some(Tok::Literal(octets)) => Ok((FetchValue::Bytes(octets.clone()), at + 1)),
        Some(token @ (Tok::Atom(_) | Tok::Quoted(_))) => {
            Ok((FetchValue::Atom(token.text()), at + 1))
        }
        Some(Tok::Open) => {
            let (group, end) = group_at(tokens, at)?;
            Ok((FetchValue::Atom(group), end))
        }
        Some(_) => Err(MailError::Io(
            "FETCH failed: an item had no value".to_string(),
        )),
        None => Err(MailError::Io(
            "FETCH failed: the item list ended early".to_string(),
        )),
    }
}

/// A parenthesised group, rendered back with its nesting intact: `(\\Seen)`
/// for FLAGS, `("TEXT" ("PLAIN" ("CHARSET" "US-ASCII")))` for BODYSTRUCTURE.
/// Flattening the levels instead would hand 3c a `BODYSTRUCTURE` whose
/// structure is gone, and a FETCH item list can nest as deep as the server
/// likes. Members that were quoted on the wire, or that contain whitespace,
/// come back quoted so the rendering can be read again; a literal inside a
/// group is rare enough to be rendered as its lossy text.
fn group_at(tokens: &[Tok], at: usize) -> Result<(String, usize), MailError> {
    let mut group = String::new();
    let mut depth = 0usize;
    let mut end = at;
    let mut spaced = false;
    while let Some(token) = tokens.get(end) {
        match token {
            Tok::Open => {
                if spaced {
                    group.push(' ');
                }
                depth += 1;
                group.push('(');
                spaced = false;
            }
            Tok::Close => {
                depth -= 1;
                group.push(')');
                spaced = true;
                if depth == 0 {
                    return Ok((group, end + 1));
                }
            }
            other => {
                if spaced {
                    group.push(' ');
                }
                let text = other.text();
                if matches!(other, Tok::Quoted(_)) || text.contains(char::is_whitespace) {
                    group.push_str(&quote(&text));
                } else {
                    group.push_str(&text);
                }
                spaced = true;
            }
        }
        end += 1;
    }
    Err(MailError::Io(
        "FETCH failed: an item list was left open by the server".to_string(),
    ))
}

/// `* <n> FETCH (name value name value ...)` → one result. Names are
/// upper-cased and an odd number of items is the same protocol error
/// IMAPClient raises (`response_parser.py:136-140`); the untagged number is
/// kept as `seq` exactly as IMAPClient keeps it as `SEQ`, and the key is the
/// `UID` item when there is one (probe 7).
fn parse_fetch(pieces: &[Piece]) -> Result<Option<FetchResult>, MailError> {
    let (seq, items) = match pieces.first().and_then(Piece::line).and_then(fetch_head) {
        Some(head) => head,
        None => return Ok(None),
    };
    let mut tail = vec![Piece::Line(items.to_string())];
    tail.extend_from_slice(&pieces[1..]);
    let toks = tokens(&tail)?;
    let start = match toks.first() {
        Some(Tok::Open) => 1,
        _ => {
            return Err(MailError::Io(format!(
                "FETCH failed: message {seq} was not answered with an item list"
            )));
        }
    };
    let mut parsed = BTreeMap::new();
    let mut at = start;
    while let Some(token) = toks.get(at) {
        if token == &Tok::Close {
            break;
        }
        if !matches!(token, Tok::Atom(_) | Tok::Quoted(_)) {
            return Err(MailError::Io(format!(
                "FETCH failed: message {seq} carried an item name that was not an atom"
            )));
        }
        let name = token.text().to_uppercase();
        let (value, next) = value_at(&toks, at + 1)?;
        parsed.insert(name, value);
        at = next;
    }
    if at >= toks.len() || toks[at] != Tok::Close {
        return Err(MailError::Io(format!(
            "FETCH failed: the item list for message {seq} was never closed"
        )));
    }
    let uid = match parsed.get("UID") {
        Some(value) => value.as_text().parse::<i64>().ok(),
        None => None,
    };
    Ok(Some(FetchResult {
        seq,
        uid,
        items: parsed,
    }))
}

/// The key IMAPClient would have used for this response (probe 7): the UID, or
/// the untagged number for a server that did not echo one.
fn fetch_key(result: &FetchResult) -> i64 {
    result.uid.unwrap_or(result.seq)
}

/// `* LIST (\HasNoChildren) "/" "INBOX"`, and the same with a literal name —
/// `* LIST (\Junk) "/" {6}` then `Foo\Bar` — where the octets are verbatim and
/// quoted names carry `\\` escapes (probe 15). A `NIL` or empty delimiter means
/// the root, which is what `LIST "" "*"` answers for the mailbox itself.
fn parse_list(pieces: &[Piece]) -> Result<Option<Folder>, MailError> {
    let rest = match pieces.first().and_then(Piece::line) {
        Some(line) => match line.strip_prefix("* LIST") {
            Some(rest) => rest.trim_start(),
            None => return Ok(None),
        },
        None => return Ok(None),
    };
    let mut tail = vec![Piece::Line(rest.to_string())];
    tail.extend_from_slice(&pieces[1..]);
    let toks = tokens(&tail)?;
    let mut at = 0usize;
    let mut flags: Vec<String> = Vec::new();
    if toks.get(at) == Some(&Tok::Open) {
        at += 1;
        while let Some(token) = toks.get(at) {
            if token == &Tok::Close {
                at += 1;
                break;
            }
            flags.push(token.text());
            at += 1;
        }
    }
    let delimiter = match toks.get(at) {
        Some(Tok::Quoted(text)) | Some(Tok::Atom(text)) if text != "NIL" => Some(text.clone()),
        Some(Tok::Quoted(text)) if text.is_empty() => None,
        _ => None,
    };
    at += 1;
    let name = match toks.get(at) {
        Some(Tok::Quoted(text)) => text.clone(),
        Some(Tok::Atom(text)) => text.clone(),
        Some(Tok::Literal(octets)) => String::from_utf8_lossy(octets).into_owned(),
        Some(&Tok::Open) | Some(&Tok::Close) | None => {
            return Err(MailError::Io(
                "LIST failed: the server answered without a mailbox name".to_string(),
            ));
        }
    };
    Ok(Some(Folder {
        flags,
        delimiter,
        name,
    }))
}

/// The space-separated atoms after a known untagged marker — `CAPABILITY`,
/// `ENABLED`, `ENABLED UTF8=ACCEPT` (a server may send `ENABLED` unsolicited
/// for an extension it assumed; IMAPClient reads it the same way and ignores
/// it unless the client asked).
fn parse_atoms(line: &str, marker: &str) -> Vec<String> {
    match line.strip_prefix(marker) {
        Some(rest) => rest
            .split_whitespace()
            .filter(|word| !word.starts_with('(') && !word.starts_with(')'))
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    }
}

/// Fold one untagged line into what we know about the selected mailbox: `* 4
/// EXISTS` puts the *number* first and the verb second, while `* FLAGS ()` and
/// `* OK [UIDNEXT 4]` put the verb first, so the two shapes are matched
/// separately rather than through one head/tail split.
/// `* 4 EXISTS`, `* 0 RECENT`, `* FLAGS (...)` and the `* OK [CODE]` lines a
/// SELECT answers with (probe 5). IMAPClient's `_process_select_response`
/// (`imapclient.py:841`) reads the same set.
fn note_mailbox_line(mailbox: &mut Mailbox, line: &str) {
    let rest = match line.strip_prefix("* ") {
        Some(rest) => rest,
        None => return,
    };
    let (head, tail) = match rest.split_once(' ') {
        Some((head, tail)) => (head, tail.trim_start()),
        None => (rest, ""),
    };
    match (head, tail) {
        ("FLAGS", flags) => mailbox.flags = parse_flag_list(flags),
        ("ENABLED", _) | ("CAPABILITY", _) => {}
        ("OK", code) | ("PREAUTH", code) | ("BYE", code) => {
            let Some((name, params)) = response_code(code) else {
                return;
            };
            match name {
                "UIDVALIDITY" => mailbox.uidvalidity = params.parse::<i64>().ok(),
                "UIDNEXT" => mailbox.uidnext = params.parse::<i64>().ok(),
                "PERMANENTFLAGS" => mailbox.permanent_flags = Some(parse_flag_list(params)),
                // The server's word beats ours: a SELECT of a mailbox it will
                // not let us write returns READ-ONLY (probe 5), and a STORE
                // against it is the mistake this field exists to prevent.
                "READ-ONLY" => mailbox.readonly = true,
                _ => {}
            }
        }
        // `* 4 EXISTS`: the head is the count. A head that is not a number is
        // a server that does not speak IMAP4rev1; 0 leaves the mailbox empty,
        // which is the least harmful reading of it.
        (count, "EXISTS") => mailbox.exists = count.parse().unwrap_or_default(),
        (count, "RECENT") => mailbox.recent = count.parse().unwrap_or_default(),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// The connection
// ---------------------------------------------------------------------------

/// A live IMAP connection: the socket, the tag counter, what the server said
/// about itself, and the selected mailbox. v1 has no equivalent type — `imaplib`
/// keeps this inside `IMAP4` — so the fields stand in for its `tagpre` and
/// `tagnum`, `self.capabilities`, `self.state` and `self.is_readonly`
/// (probes 3, 5 and 18).
pub struct ImapConnection {
    wire: Wire,
    host: String,
    greeting: String,
    tag_prefix: String,
    tag_num: u32,
    capabilities: Vec<String>,
    mailbox: Option<Mailbox>,
    timeout: Duration,
    /// The text of an untagged `* BYE`, kept because it poisons every later
    /// command (probe 20) — imaplib's `untagged_responses['BYE']`.
    bye: Option<String>,
}

impl ImapConnection {
    /// v1's `open_client` (`imap_handler.py:269-279`) end to end, same argument
    /// order: dial, greet, log in. v1 swallows every failure and answers `None`
    /// (`:277-279`); here the reason travels, because 3b has to render it the
    /// way v1 renders `str(exc)` and it cannot do that from a `None`.
    ///
    /// A `port` of 0 is the case v1 never has — its provider table always names
    /// one (`providers.py:46-56` gives 993) — and it resolves the way
    /// IMAPClient's own default does: 993 with TLS, 143 without (probe 2).
    pub fn open(
        host: &str,
        port: u16,
        tls: bool,
        user: &str,
        password: &str,
        timeout: Duration,
    ) -> Result<Self, MailError> {
        let port = if port == 0 {
            if tls { IMAPS_PORT } else { IMAP_PORT }
        } else {
            port
        };
        let mut connection = Self::connect(host, port, tls, timeout)?;
        connection.login(user, password)?;
        Ok(connection)
    }

    /// Open the transport and read the greeting. imaplib accepts `* OK` and
    /// `* PREAUTH` and aborts on anything else (probe 18); a `* BYE` greeting
    /// is a server refusing us, which is an error with the server's own text.
    ///
    /// One timeout, applied to the dial and then to every read and write on the
    /// socket, which is what v1 gets from
    /// `imapclient.IMAPClient(..., timeout=timeout)` (`imap_handler.py:274`):
    /// imaplib hands the number to `socket.create_connection` and every read
    /// afterwards is a blocking read on that same socket (probe 4). The greeting
    /// therefore rides on the caller's budget rather than a separate one.
    pub fn connect(host: &str, port: u16, tls: bool, timeout: Duration) -> Result<Self, MailError> {
        let address = resolve(host, port, timeout)?;
        let socket = TcpStream::connect_timeout(&address, timeout).map_err(|error| {
            transport_error(&format!("IMAP connect to {host}:{port}"), &error, timeout)
        })?;
        let wire = if tls {
            Wire::Tls(Box::new(handshake(socket, host, timeout)?))
        } else {
            Wire::Plain(BufReader::new(socket))
        };
        let mut connection = Self {
            wire,
            host: host.to_string(),
            greeting: String::new(),
            tag_prefix: int2ap(tag_seed()),
            tag_num: 0,
            capabilities: Vec::new(),
            mailbox: None,
            timeout,
            bye: None,
        };
        connection.wire.set_timeouts(timeout)?;
        let raw = connection.read_line()?;
        let greeting = body_of(&raw).to_string();
        if !greeting.starts_with("* OK") && !greeting.starts_with("* PREAUTH") {
            return Err(MailError::Io(format!(
                "IMAP connect to {host}:{port} failed: {greeting}"
            )));
        }
        connection.note_untagged(&[Piece::Line(greeting.clone())]);
        connection.greeting = greeting;
        // imaplib's `_connect` asks for CAPABILITY straight after the greeting
        // and refuses a server that does not advertise IMAP4rev1; probed, the
        // greeting's own `[CAPABILITY ...]` code does not satisfy it — the
        // command is always sent — but reading it first costs nothing and saves
        // the round trip on a server that sends it.
        connection.probe_capabilities()?;
        if !connection.has_capability("IMAP4rev1") && !connection.has_capability("IMAP4") {
            return Err(MailError::Io(format!(
                "IMAP connect to {host}:{port} failed: server not IMAP4 compliant: {}",
                connection.capabilities.join(" ")
            )));
        }
        Ok(connection)
    }

    /// What the server's greeting line said, kept because imaplib keeps it as
    /// `welcome` and because the `[CAPABILITY ...]` a modern server puts there
    /// is the cheapest capability probe there is.
    pub fn greeting(&self) -> &str {
        &self.greeting
    }

    /// The capabilities we know, from the greeting, from a SELECT's
    /// `* OK [CAPABILITY ...]`, or from the `CAPABILITY` command — the three
    /// sources IMAPClient reads them from (`imapclient.py:635-665`).
    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
    }

    /// Case-folded capability test, as IMAPClient's `has_capability` does it.
    pub fn has_capability(&self, capability: &str) -> bool {
        let wanted = capability.to_uppercase();
        self.capabilities
            .iter()
            .any(|have| have.to_uppercase() == wanted)
    }

    /// The selected mailbox, `None` before a SELECT. `readonly` is what makes a
    /// STORE legal, which is why this is kept rather than thrown away.
    pub fn mailbox(&self) -> Option<&Mailbox> {
        self.mailbox.as_ref()
    }

    /// imaplib's `tagpre + tagnum`: four letters, then a counter that starts at
    /// 1 and is never reused on a connection (probe 3).
    fn next_tag(&mut self) -> String {
        self.tag_num += 1;
        format!("{}{}", self.tag_prefix, self.tag_num)
    }

    /// One line from the server, terminator included. `_MAXLINE` (probe 10) is
    /// the ceiling: past it the stream is not recoverable, so the connection
    /// dies instead of buffering a server's mistake.
    fn read_line(&mut self) -> Result<String, MailError> {
        let timeout = self.timeout;
        let host = self.host.clone();
        let mut raw: Vec<u8> = Vec::new();
        self.wire
            .reader()
            .read_until(b'\n', &mut raw)
            .map_err(|error| {
                transport_error(&format!("read from IMAP server {host}"), &error, timeout)
            })?;
        if raw.is_empty() {
            return Err(MailError::Io(format!(
                "the IMAP server {host} closed the connection"
            )));
        }
        if raw.len() > MAX_LINE {
            return Err(MailError::Io(format!(
                "the IMAP server {host} sent a line longer than {MAX_LINE} bytes; the connection is abandoned, as imaplib abandons it"
            )));
        }
        Ok(String::from_utf8_lossy(&raw).into_owned())
    }

    /// Exactly `count` octets, the payload a `{N}` marker promised (probe 9).
    /// These are raw bytes and stay raw: a literal can be any octet at all,
    /// including CR, LF and bytes that are not UTF-8.
    fn read_octets(&mut self, count: usize) -> Result<Vec<u8>, MailError> {
        let timeout = self.timeout;
        let host = self.host.clone();
        if count > MAX_LINE {
            return Err(MailError::Io(format!(
                "the IMAP server {host} announced a literal of {count} bytes, past the {MAX_LINE} byte limit"
            )));
        }
        let mut buffer = vec![0u8; count];
        self.wire
            .reader()
            .read_exact(&mut buffer)
            .map_err(|error| {
                transport_error(&format!("literal from IMAP server {host}"), &error, timeout)
            })?;
        Ok(buffer)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), MailError> {
        let timeout = self.timeout;
        let host = self.host.clone();
        let writer = self.wire.writer();
        writer.write_all(bytes).map_err(|error| {
            transport_error(&format!("write to IMAP server {host}"), &error, timeout)
        })?;
        writer.flush().map_err(|error| {
            transport_error(&format!("write to IMAP server {host}"), &error, timeout)
        })?;
        Ok(())
    }

    /// One untagged response: its first line, then the octets of a `{N}`
    /// literal, then the lines that close whatever was left open. A
    /// `* 11 FETCH (UID 11 BODY[] {21}` line is not finished until the `)` on
    /// the next line arrives, which is the whole reason a response is read as
    /// pieces instead of lines.
    fn read_untagged(&mut self, first: String) -> Result<Vec<Piece>, MailError> {
        let mut pieces = Vec::new();
        let mut depth = 0i32;
        let mut line = first;
        loop {
            let (delta, literal) = line_shape(&line);
            depth += delta;
            pieces.push(Piece::Line(line));
            if let Some(count) = literal {
                pieces.push(Piece::Literal(self.read_octets(count)?));
            }
            if depth <= 0 {
                return Ok(pieces);
            }
            let next = self.read_line()?;
            line = body_of(&next).to_string();
        }
    }

    /// Everything that comes back while waiting for `tag`. Untagged responses
    /// are collected and folded into the connection state as they arrive; a
    /// line carrying a different tag is skipped, which is how imaplib deals
    /// with a late reply to an abandoned command (probe 3).
    fn recv(&mut self, tag: &str, expect_bye: bool) -> Result<Reply, MailError> {
        let mut untagged: Vec<Vec<Piece>> = Vec::new();
        loop {
            // imaplib's `_check_bye()` runs between reads, after the command
            // bytes are already on their way (probe 20), so a BYE seen during
            // one command aborts the next one with the BYE text as its message
            // — and the BYE of the LOGOUT exchange is the answer, not a fault.
            if let Some(bye) = &self.bye {
                let bye = bye.clone();
                if !expect_bye {
                    return Err(MailError::Io(bye));
                }
                return Ok(Reply {
                    completion: Completion {
                        status: Status::Bye,
                        code: None,
                        text: bye,
                    },
                    untagged,
                });
            }
            let raw = self.read_line()?;
            let line = body_of(&raw).to_string();
            if line.starts_with("* ") {
                let pieces = self.read_untagged(line)?;
                self.note_untagged(&pieces);
                untagged.push(pieces);
                continue;
            }
            if line == "+" || line.starts_with("+ ") {
                // RFC 3501 only sends a continuation after a command that ends
                // in a literal. imaplib's command state machine has no case
                // for one arriving unasked either, so it is noise: keep
                // waiting for the completion.
                continue;
            }
            if let Some(completion) = parse_completion(tag, &line) {
                return Ok(Reply {
                    completion,
                    untagged,
                });
            }
        }
    }

    /// The state an untagged response leaves behind: capabilities, and the
    /// mailbox metadata a SELECT answers with. Everything else is the caller's
    /// to read out of the [`Reply`].
    fn note_untagged(&mut self, pieces: &[Piece]) {
        let Some(line) = pieces.first().and_then(Piece::line) else {
            return;
        };
        if line.starts_with("* CAPABILITY") {
            self.capabilities = parse_atoms(line, "* CAPABILITY");
        }
        if let Some(bye) = line.strip_prefix("* BYE") {
            self.bye = Some(bye.trim().to_string());
        }
        if let Some(rest) = line
            .strip_prefix("* OK")
            .or_else(|| line.strip_prefix("* PREAUTH"))
            .map(str::trim_start)
            && let Some((code, params)) = response_code(rest)
            && code == "CAPABILITY"
            && !params.is_empty()
        {
            self.capabilities = params.split_whitespace().map(str::to_string).collect();
        }
        if let Some(mailbox) = self.mailbox.as_mut() {
            note_mailbox_line(mailbox, line);
        }
    }

    /// Send one command and take its reply. `literal` is the payload of the
    /// `{N}` the command line ends with; the continuation wait is probe 9 —
    /// IMAPClient skips the wait when the server advertises `LITERAL+`
    /// (`imapclient.py:1713`), and we always wait, so there is one code path
    /// and it works on a server without the extension.
    fn command(
        &mut self,
        verb: &str,
        args: &str,
        literal: Option<&[u8]>,
    ) -> Result<Reply, MailError> {
        self.command_with(verb, args, literal, false)
    }

    /// The same command with the one thing that differs between verbs: LOGOUT
    /// may be answered by an untagged `* BYE` instead of a completion
    /// (probe 20). Everything else about sending a command is shared, which is
    /// why this is the parent and [`ImapConnection::command`] the wrapper.
    fn command_with(
        &mut self,
        verb: &str,
        args: &str,
        literal: Option<&[u8]>,
        expect_bye: bool,
    ) -> Result<Reply, MailError> {
        let tag = self.next_tag();
        let head = if args.is_empty() {
            format!("{tag} {verb}")
        } else {
            format!("{tag} {verb} {args}")
        };
        let line = match literal {
            Some(payload) => format!("{head} {{{}}}\r\n", payload.len()),
            None => format!("{head}\r\n"),
        };
        self.send(line.as_bytes())?;
        if let Some(payload) = literal {
            self.expect_continuation()?;
            self.send(payload)?;
            self.send(b"\r\n")?;
        }
        self.recv(&tag, expect_bye)
    }

    /// The `+ ...` a server sends before accepting a literal's octets.
    fn expect_continuation(&mut self) -> Result<(), MailError> {
        let raw = self.read_line()?;
        let line = body_of(&raw).to_string();
        if line == "+" || line.starts_with("+ ") {
            return Ok(());
        }
        Err(MailError::Io(format!(
            "the IMAP server refused the literal: {line}"
        )))
    }

    /// Ask for the capabilities once and keep them. This is the probe that
    /// decides whether `UID MOVE` can be used (probe 14), and it is cached
    /// because a greeting or a SELECT usually already carried the answer.
    fn probe_capabilities(&mut self) -> Result<(), MailError> {
        if !self.capabilities.is_empty() {
            return Ok(());
        }
        let reply = self
            .command("CAPABILITY", "", None)?
            .checked("CAPABILITY")?;
        self.capabilities = reply
            .untagged
            .iter()
            .filter_map(|pieces| pieces.first().and_then(Piece::line))
            .find(|line| line.starts_with("* CAPABILITY"))
            .map(|line| parse_atoms(line, "* CAPABILITY"))
            .unwrap_or_default();
        Ok(())
    }
}

/// imaplib hands the host to `socket.create_connection`, which resolves every
/// family and tries them in order; `to_socket_addrs` gives the same list and we
/// dial the first. The divergence is recorded: a host whose first record is
/// dead fails here instead of falling through to the next one.
fn resolve(host: &str, port: u16, timeout: Duration) -> Result<std::net::SocketAddr, MailError> {
    use std::net::ToSocketAddrs;
    let mut addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| transport_error(&format!("DNS for {host}"), &error, timeout))?;
    match addresses.next() {
        Some(address) => Ok(address),
        None => Err(MailError::Io(format!("no address for {host}:{port}"))),
    }
}

/// TLS with the OS trust store and hostname verification, which is what
/// `ssl.create_default_context()` gives v1 — its default context verifies the
/// chain and the hostname, so an unverified server is an exception that
/// `open_client` turns into `None` (`imap_handler.py:277-279`). `ring` is the
/// provider because `ring` is the provider already in the build; the store
/// comes from `rustls-native-certs` because that is the OS store; `webpki-roots`
/// stays unwired and is the documented fallback if a host has no system store.
fn handshake(
    socket: TcpStream,
    host: &str,
    timeout: Duration,
) -> Result<StreamOwned<ClientConnection, TcpStream>, MailError> {
    let loaded = rustls_native_certs::load_native_certs();
    let mut roots = rustls::RootCertStore::empty();
    let (_, rejected) = roots.add_parsable_certificates(loaded.certs);
    if roots.is_empty() {
        return Err(MailError::Io(format!(
            "this system's trust store gave no usable root certificate ({rejected} certificates rejected as roots, {} store errors); webpki-roots 1.0.12 is the documented fallback for a host with no system store",
            loaded.errors.len()
        )));
    }
    // `builder()` takes the process crypto provider, which this build resolves
    // from crate features alone: `cargo tree -f "{p} {f}"` answers
    // `rustls v0.23.48 ring,std,tls12` at every edge in the graph, so `ring` is
    // the one unambiguous provider — no `aws_lc_rs`, no `custom-provider`. The
    // explicit `crypto::ring::default_provider()` is `#[deprecated]` in 0.23.48
    // (post-quantum coverage, not correctness) and its parts
    // (`SUPPORTED_SIG_ALGS`, the `Ring` seam impls) are private, so re-building
    // the provider by hand to dodge the lint is not on the table. Resolved from
    // features is the path that keeps the provider honest and the build free of
    // silenced lints.
    // `builder()` already pins the safe protocol-version set — TLS 1.3, plus
    // TLS 1.2 through the `tls12` feature. `builder_with_protocol_versions` is
    // the variant that would let us ask for less, which is not wanted.
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| {
        MailError::Io(format!(
            "IMAP host {host} is not a DNS name, so its certificate cannot be verified"
        ))
    })?;
    let client = ClientConnection::new(Arc::new(config), name)
        .map_err(|error| MailError::Io(format!("TLS setup for {host}: {error}")))?;
    let mut stream = StreamOwned::new(client, socket);
    // The socket is blocking and already carries the caller's read and write
    // timeout, so `complete_io` blocks until the exchange is done or the server
    // has failed us — which is where v1's `ssl` handshake would raise.
    stream
        .conn
        .complete_io(&mut stream.sock)
        .map_err(|error| transport_error(&format!("TLS handshake with {host}"), &error, timeout))?;
    Ok(stream)
}

// ---------------------------------------------------------------------------
// The twelve protocol methods — v1's `_ImapClient` (`imap_handler.py:24-35`)
// ---------------------------------------------------------------------------

impl ImapClient for ImapConnection {
    /// `LOGIN <user> <password>` — v1 `imap_handler.py:275`. imaplib quotes the
    /// password and leaves the userid bare (probe 17), which breaks a userid
    /// containing a space; IMAPClient quotes both, so we quote both, escaping
    /// `\` and `"` as RFC 3501 requires.
    fn login(&mut self, user: &str, password: &str) -> Result<(), MailError> {
        self.command(
            "LOGIN",
            &format!("{} {}", quote(user), quote(password)),
            None,
        )?
        .checked("login")?;
        Ok(())
    }

    /// `SELECT` read-write, `EXAMINE` read-only — v1
    /// `select_folder(folder, readonly=False)` (`imap_handler.py:288`, `:327`,
    /// `:401`, `:437`, `:543`). The default is read-write (probe 5): v1's ingest
    /// selects `readonly=True` (`:288`) and its write paths select without it,
    /// which is why the flag is a parameter and never a policy here.
    ///
    /// The mailbox record is installed *before* the command leaves, so the
    /// untagged `* n EXISTS`, `* n RECENT`, `[UIDVALIDITY ...]` and
    /// `[PERMANENTFLAGS ...]` answers fold into it as they arrive; an
    /// unsolicited `* n EXISTS` during a later command keeps updating the same
    /// record, which is what RFC 3501 asks for and what IMAPClient's
    /// `_process_select_response` (`imapclient.py:841`) keeps.
    fn select_folder(&mut self, folder: &str, readonly: bool) -> Result<Mailbox, MailError> {
        self.mailbox = Some(Mailbox {
            name: folder.to_string(),
            readonly,
            ..Mailbox::default()
        });
        let verb = if readonly { "EXAMINE" } else { "SELECT" };
        let reply = self
            .command(verb, &quote(folder), None)?
            .checked("select_folder")?;
        // RFC 3501 sends the `READ-WRITE` / `READ-ONLY` code on the tagged
        // completion as often as on an untagged `* OK`, and IMAPClient takes
        // either (`imapclient.py:841`). `readonly` is the field that decides
        // whether a STORE is legal, so the completion has to fold in too —
        // otherwise a read-write SELECT of a mailbox the server will not let
        // us write leaves us believing it is writable.
        if let Some(mailbox) = self.mailbox.as_mut()
            && let Some((code, _)) = &reply.completion.code
        {
            match code.as_str() {
                "READ-ONLY" => mailbox.readonly = true,
                "READ-WRITE" => mailbox.readonly = false,
                _ => {}
            }
        }
        match self.mailbox.clone() {
            Some(mailbox) => Ok(mailbox),
            None => Err(MailError::Io(
                "select_folder failed: the selected mailbox state went away".to_string(),
            )),
        }
    }

    /// `UID SEARCH <criteria>` — v1 `search(["UID", "<wm+1>:*"])` and
    /// `search(["SINCE", "<date>"])` (`imap_handler.py:290`, `:360`), which
    /// IMAPClient turns into exactly those two commands (probe 6). UIDs are
    /// returned, never sequence numbers, because that is what v1's
    /// `_ImapClient.search` promises (`:24`) and what the watermark is built
    /// from (`:299-306`).
    ///
    /// Nothing is dropped: the list is exactly what the server's `* SEARCH`
    /// lines said, because v1's `_ImapClient.search` (`imap_handler.py:24`)
    /// promises every UID and the watermark loop consumes all of them
    /// (`imap_handler.py:299-306`). v1's own cap, `_SEARCH_LIMIT = 10`
    /// (`imap_handler.py:54`), is the newest-ten slice at `imap_handler.py:361`
    /// and belongs to 3b — see [`SEARCH_LIMIT`].
    fn search(&mut self, criteria: &[Search]) -> Result<Vec<i64>, MailError> {
        let args = if criteria.is_empty() {
            "ALL".to_string()
        } else {
            criteria
                .iter()
                .map(Search::to_imap)
                .collect::<Vec<String>>()
                .join(" ")
        };
        let reply = self.command("UID SEARCH", &args, None)?.checked("search")?;
        let mut ids: Vec<i64> = Vec::new();
        for pieces in reply.with_prefix("* SEARCH") {
            let Some(line) = pieces.first().and_then(Piece::line) else {
                continue;
            };
            let tail = line.strip_prefix("* SEARCH").unwrap_or(line);
            ids.extend(parse_search_ids(tail)?);
        }
        Ok(ids)
    }

    /// `UID FETCH <set> (<items>)` — v1 `fetch(uids, [_IMAP_FETCH_HEADER])`
    /// (`imap_handler.py:293`, `:364`, `:402`, `:438`). The map is keyed by UID,
    /// which is how IMAPClient keys its dict whenever the response carries a
    /// `UID` item (probe 7); `seq` is kept on the result because IMAPClient also
    /// returns a `SEQ` key (`imapclient.py:1370-1372`) and a server that omits
    /// `UID` can only be keyed that way.
    ///
    /// IMAPClient's third argument, `modifiers` (`imapclient.py:1347`,
    /// `CHANGEDSINCE` for RFC 4551 CONDSTORE), is not ported: v1 never passes it
    /// and `UNCHANGEDSINCE` needs a `CONDSTORE` `PERMANENTFLAGS` mailbox we never
    /// ask for. If it ever is wanted, it belongs between `)` and the tag here.
    ///
    /// An empty `data` sends `UID FETCH <set> ()`, which a server answers `NO` —
    /// the same failure CPython gets, since IMAPClient has no default item list.
    fn fetch(
        &mut self,
        uids: &[i64],
        data: &[&str],
    ) -> Result<BTreeMap<i64, FetchResult>, MailError> {
        if uids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let items = format!("({})", data.join(" "));
        let reply = self
            .command(
                "UID FETCH",
                &format!("{} {}", message_set(uids), items),
                None,
            )?
            .checked("fetch")?;
        let mut fetched = BTreeMap::new();
        for pieces in reply.fetches() {
            if let Some(result) = parse_fetch(pieces)? {
                let key = fetch_key(&result);
                fetched.insert(key, result);
            }
        }
        Ok(fetched)
    }

    /// `APPEND <folder> (<flags>) {<n>}`, then the continuation, then the
    /// octets — v1 `append(drafts, msg.as_bytes(), flags=[b"\\Draft",
    /// b"\\Seen"])` (`imap_handler.py:468`). There is no INTERNALDATE argument:
    /// v1 never passes IMAPClient's `msg_time` (probe 16), so the server's
    /// arrival time stands, and 3b must not go looking for a date it never set.
    ///
    /// The octets always wait for `+ ...` (probe 9). IMAPClient skips the wait
    /// when the server advertises `LITERAL+` (`imapclient.py:1713`); skipping it
    /// against a server that does not is a deadlock, and one code path is worth
    /// the round trip a draft append can afford.
    fn append(&mut self, folder: &str, msg: &[u8], flags: &[&str]) -> Result<(), MailError> {
        let args = if flags.is_empty() {
            quote(folder)
        } else {
            format!("{} ({})", quote(folder), flags.join(" "))
        };
        self.command("APPEND", &args, Some(msg))?
            .checked("append")?;
        Ok(())
    }

    /// `UID STORE <set> +FLAGS (\\Deleted)` — v1 `delete_messages([uid])`
    /// (`imap_handler.py:544`, `:564`). IMAPClient's `delete_messages` adds the
    /// flag and does not expunge (probe 13); v1 then calls `expunge([uid])`
    /// itself (`:545`). Keeping that split here means a delete can still be
    /// undone by a `-FLAGS`, exactly as it can in v1.
    fn delete_messages(&mut self, uids: &[i64]) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        self.command(
            "UID STORE",
            &format!("{} +FLAGS (\\Deleted)", message_set(uids)),
            None,
        )?
        .checked("delete_messages")?;
        Ok(())
    }

    /// `UID EXPUNGE <set>` when ids are given, plain `EXPUNGE` when they are
    /// not — v1 `expunge([uid])` (`imap_handler.py:545`, `:565`). The UID form
    /// needs the `UIDPLUS` extension; the server's `NO` is returned as the
    /// error rather than papered over, which is what v1's `try/except` at
    /// `:569` turns into `{"error": str(exc)}`.
    fn expunge(&mut self, uids: &[i64]) -> Result<(), MailError> {
        if uids.is_empty() {
            self.command("EXPUNGE", "", None)?.checked("expunge")?;
        } else {
            self.command("UID EXPUNGE", &message_set(uids), None)?
                .checked("expunge")?;
        }
        Ok(())
    }

    /// `UID STORE <set> FLAGS (<flags>)` — v1 `set_flags([uid],
    /// [b"\\Seen"])` (`imap_handler.py:549`, `:553`): replace, not add, because
    /// IMAPClient defaults `silent=False` and sends `FLAGS` (probe 13). Flags go
    /// out as atoms joined by spaces, unquoted, which is what IMAPClient does
    /// with the `b"\\Seen"` v1 hands it; a flag containing a space is illegal in
    /// both implementations.
    fn set_flags(&mut self, uids: &[i64], flags: &[&str]) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        self.command(
            "UID STORE",
            &format!("{} FLAGS ({})", message_set(uids), flags.join(" ")),
            None,
        )?
        .checked("set_flags")?;
        Ok(())
    }

    /// `UID MOVE <set> <folder>`, falling back to `UID COPY` +
    /// `UID STORE +FLAGS (\\Deleted)` + `UID EXPUNGE` — v1 `move([uid], spam)`
    /// (`imap_handler.py:561`) whose `except` arm runs those three (`:562-565`).
    ///
    /// The fallback moves *inside* the method deliberately. v1 probes nothing
    /// and discovers the missing `UID MOVE` by catching whatever the server's
    /// `NO` turns into (probe 14), which also swallows a genuine copy failure.
    /// Here `CAPABILITY` is asked for once per connection (`probe_capabilities`)
    /// and the decision is made before the first byte of the move; the three
    /// commands are the same three v1 sends, so the wire traffic for a MOVE-less
    /// server is identical.
    fn move_messages(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        self.probe_capabilities()?;
        if self.has_capability("MOVE") {
            self.command(
                "UID MOVE",
                &format!("{} {}", message_set(uids), quote(folder)),
                None,
            )?
            .checked("move")?;
            return Ok(());
        }
        self.copy(uids, folder)?;
        self.delete_messages(uids)?;
        self.expunge(uids)
    }

    /// `UID COPY <set> <folder>` — v1 `copy([uid], spam)`
    /// (`imap_handler.py:563`). The mailbox name is quoted, so a name with a
    /// space or a `\` in it survives (probe 15).
    fn copy(&mut self, uids: &[i64], folder: &str) -> Result<(), MailError> {
        if uids.is_empty() {
            return Ok(());
        }
        self.command(
            "UID COPY",
            &format!("{} {}", message_set(uids), quote(folder)),
            None,
        )?
        .checked("copy")?;
        Ok(())
    }

    /// `LIST "" "*"` — v1 `list_folders()` (`imap_handler.py:35`, used by
    /// `_find_folder`/`_find_spam_folder`/`_find_drafts_folder` at `:57-88`).
    /// Each entry is the tuple IMAPClient returns (probe 15): flags, delimiter
    /// (`None` for a top-level `NIL`), name. Quoted names unescape `\` and
    /// `"`, literal names arrive verbatim, which is what IMAPClient's
    /// `response_parser` does with a `{N}` name.
    fn list_folders(&mut self) -> Result<Vec<Folder>, MailError> {
        let reply = self
            .command("LIST", "\"\" \"*\"", None)?
            .checked("list_folders")?;
        let mut folders = Vec::new();
        for pieces in reply.with_prefix("* LIST") {
            if let Some(folder) = parse_list(pieces)? {
                folders.push(folder);
            }
        }
        Ok(folders)
    }

    /// `LOGOUT` — v1's `logout()` (`imap_handler.py:34`), which the context
    /// managers reach on the way out and `_run_imap`'s `finally` relies on, so
    /// a spurious failure here would turn a clean shutdown into an error entry.
    /// BYE is the expected answer (probe 20): the untagged `* BYE` a real
    /// server sends is accepted in place of a completion, a tagged `BYE` is
    /// accepted too, and only `NO`/`BAD` are errors — `BAD` is what imaplib
    /// itself raises, `NO` is what IMAPClient's `_check_resp` would raise.
    ///
    /// Divergence that could not be closed, because the reference does not
    /// decide it: IMAPClient's `logout()` (`imapclient.py:539-544`) demands
    /// `typ == "BYE"` through `_check_resp`, so a server that answers with a
    /// bare tagged `OK` fails there, while imaplib's `logout()`
    /// (`imaplib.py:739-749`) raises on nothing at all, and RFC 3501 makes the
    /// untagged `BYE` a required response. v1 never sees the difference — all
    /// six `client.logout()` calls are wrapped in
    /// `try: ... except Exception: pass` (`capability.py:174, 286, 373, 511,
    /// 562, 606`) — so this port takes the permissive verdict: BYE, untagged or
    /// tagged, or OK is success, NO and BAD are errors. A cleanup path that
    /// does not fail on a completion a server is entitled to send is worth more
    /// here than the stricter rule, and 3b discards the error either way.
    fn logout(&mut self) -> Result<(), MailError> {
        let reply = self.command_with("LOGOUT", "", None, true)?;
        if reply.completion.status == Status::Bye {
            return Ok(());
        }
        reply.checked("logout")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    /// A scripted IMAP server on an ephemeral localhost port.
    ///
    /// Every protocol test below is driven against this over plaintext, which
    /// is what v1's `tls=False` provider entry gets (`providers.py:46-56`):
    /// the point of these tests is the protocol, and the TLS arm of [`Wire`]
    /// is a rustls call whose correctness is rustls'. `{TAG}` in a reply is
    /// replaced with the tag of the command being answered, because the tag
    /// prefix is random by design (probe 3), so no test can hard-code one.
    struct Script {
        greeting: &'static str,
        capabilities: &'static str,
        /// (`substring of the command`, `what to write back`), first match
        /// wins and is consumed, so a command answered twice gets the second
        /// entry on the second call.
        replies: Vec<(&'static str, &'static str)>,
        /// Answer the greeting and then say nothing, to test the timeout.
        silent: bool,
    }

    impl Script {
        fn new(replies: Vec<(&'static str, &'static str)>) -> Script {
            Script {
                greeting: "* OK fake imap ready",
                capabilities: "IMAP4rev1",
                replies,
                silent: false,
            }
        }
    }

    struct FakeServer {
        port: u16,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl FakeServer {
        fn start(script: Script) -> Result<FakeServer, MailError> {
            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|error| MailError::Io(format!("fake server could not bind: {error}")))?;
            let port = listener
                .local_addr()
                .map_err(|error| MailError::Io(format!("fake server has no address: {error}")))?
                .port();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let watched = Arc::clone(&seen);
            // The handle is dropped on purpose: the thread ends when the
            // client hangs up, and no test should have to join a server that
            // a deliberate timeout has already abandoned.
            drop(std::thread::spawn(move || {
                if let Ok((socket, _)) = listener.accept() {
                    let _ = serve(socket, script, &watched);
                }
            }));
            Ok(FakeServer { port, seen })
        }

        fn client(&self) -> Result<ImapConnection, MailError> {
            self.client_with(Duration::from_secs(5))
        }

        fn client_with(&self, timeout: Duration) -> Result<ImapConnection, MailError> {
            ImapConnection::connect("127.0.0.1", self.port, false, timeout)
        }

        /// Every command line the server saw, with the tag stripped: the tag
        /// is random (probe 3), the command is what the port has to get right.
        fn commands(&self) -> Vec<String> {
            let guard = self
                .seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard
                .iter()
                .map(|entry| match entry.split_once(' ') {
                    Some((tag, rest)) if is_tag(tag) => rest.to_string(),
                    _ => entry.clone(),
                })
                .collect()
        }
    }

    fn serve(
        socket: TcpStream,
        mut script: Script,
        seen: &Mutex<Vec<String>>,
    ) -> std::io::Result<()> {
        let mut io = BufReader::new(socket);
        io.get_mut().write_all(script.greeting.as_bytes())?;
        io.get_mut().write_all(b"\r\n")?;
        if script.silent {
            std::thread::sleep(Duration::from_millis(900));
            return Ok(());
        }
        loop {
            let mut raw = String::new();
            if io.read_line(&mut raw)? == 0 {
                return Ok(());
            }
            let command = body_of(&raw).to_string();
            record(seen, command.clone());
            let tag = command
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            if let Some(count) = literal_marker(&command) {
                io.get_mut().write_all(b"+ ready for the literal\r\n")?;
                let mut payload = vec![0u8; count];
                io.read_exact(&mut payload)?;
                let mut terminator = [0u8; 2];
                io.read_exact(&mut terminator)?;
                record(
                    seen,
                    format!("literal {count}: {}", String::from_utf8_lossy(&payload)),
                );
            }
            let scripted = script
                .replies
                .iter()
                .position(|(needle, _)| command.contains(needle))
                .map(|index| script.replies.remove(index).1.to_string());
            let reply = scripted.unwrap_or_else(|| {
                if command.ends_with("CAPABILITY") {
                    format!(
                        "* CAPABILITY {}\r\n{{TAG}} OK CAPABILITY completed\r\n",
                        script.capabilities
                    )
                } else {
                    "{TAG} OK completed\r\n".to_string()
                }
            });
            io.get_mut()
                .write_all(reply.replace("{TAG}", &tag).as_bytes())?;
        }
    }

    fn record(seen: &Mutex<Vec<String>>, entry: String) {
        seen.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(entry);
    }

    /// One FETCH item's bytes, empty when the server did not send that item.
    fn item_bytes(result: &FetchResult, name: &str) -> Vec<u8> {
        result.item(name).unwrap_or_default().to_vec()
    }

    /// The message a failed call carries, which is what 3b renders into v1's
    /// `{"error": str(exc)}`. An empty string means the call did not fail, and
    /// the assertion that follows says so.
    fn error_of<T>(outcome: &Result<T, MailError>) -> String {
        outcome
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// imaplib's `tagre`: four letters then digits (probe 3).
    fn is_tag(token: &str) -> bool {
        let (prefix, counter) = token.split_at(4);
        prefix.bytes().all(|byte| byte.is_ascii_uppercase())
            && !counter.is_empty()
            && counter.bytes().all(|byte| byte.is_ascii_digit())
    }

    #[test]
    fn a_greeting_that_is_not_ok_or_preauth_refuses_the_connection() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            greeting: "* BYE no access for you",
            ..Script::new(Vec::new())
        })?;
        let outcome = server.client();
        let error = error_of(&outcome);
        assert!(
            error.contains("* BYE no access for you"),
            "the server's own text must travel: {error}"
        );
        Ok(())
    }

    #[test]
    fn preauth_is_accepted_as_a_greeting() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            greeting: "* PREAUTH root logged in",
            ..Script::new(Vec::new())
        })?;
        let connection = server.client()?;
        assert_eq!(connection.greeting(), "* PREAUTH root logged in");
        Ok(())
    }

    // Probe 18: imaplib ignores a `[CAPABILITY ...]` code in the greeting and
    // always sends the command. Ours reads the code first — the round trip is
    // saved, which is the one deliberate difference — and the greeting's code
    // still has to carry IMAP4rev1 for the connection to be accepted.
    #[test]
    fn a_greeting_code_is_enough_to_be_compliant() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            greeting: "* OK [CAPABILITY IMAP4rev1 LITERAL+ MOVE IDLE] ready",
            ..Script::new(Vec::new())
        })?;
        let connection = server.client()?;
        assert!(connection.has_capability("MOVE"));
        assert!(
            connection.has_capability("literal+"),
            "capability test ignores case"
        );
        assert!(
            !server.commands().iter().any(|seen| seen == "CAPABILITY"),
            "the greeting already answered the capability probe"
        );
        Ok(())
    }

    #[test]
    fn a_server_without_imap4rev1_is_refused() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            capabilities: "IMAP4rev2 LOGINDISABLED",
            ..Script::new(Vec::new())
        })?;
        let outcome = server.client();
        let error = error_of(&outcome);
        assert!(error.contains("server not IMAP4 compliant"), "{error}");
        Ok(())
    } // Probe 17: imaplib lets the userid go out bare and unescaped, which
    // breaks the moment it contains a space. Both halves are quoted here,
    // with `\` and `"` escaped as RFC 3501 requires.
    /// `BODY.PEEK[]` is the one item shape v1 does not use but 3b will: the
    /// section spec survives the lexer whole (`probe 19`) and the server answers
    /// with `BODY[]`, not `BODY.PEEK[]` — RFC 3501's "the FETCH command is
    /// functionally equivalent to ... except that the \\Seen flag is not set".
    #[test]
    fn a_peeked_body_keeps_its_spec_on_the_left_of_the_pair() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 51 FETCH (UID 51 BODY.PEEK[] {5}\r\nhello)\r\n{TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[51], &["BODY.PEEK[]"])?;
        assert_eq!(
            server.commands().last().map(String::as_str),
            Some("UID FETCH 51 (BODY.PEEK[])"),
            "the request keeps PEEK, that is the whole point of it"
        );
        assert_eq!(
            fetched[&51].item("BODY.PEEK[]").map(|bytes| bytes.to_vec()),
            Some(b"hello".to_vec())
        );
        Ok(())
    }

    #[test]
    fn login_quotes_both_halves_of_the_credential() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(Vec::new()))?;
        let mut connection = server.client()?;
        connection.login("us er", "p\"a\\ss")?;
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("LOGIN \"us er\" \"p\\\"a\\\\ss\""),
            "the whole command: {commands:?}"
        );
        Ok(())
    }

    // Probe 5: readonly selects with EXAMINE, and the mailbox record is the
    // untagged answer folded together — the same set IMAPClient collects in
    // `_process_select_response` (imapclient.py:841).
    #[test]
    fn select_and_examine_carry_the_mailbox_state() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "SELECT",
            "* 4 EXISTS\r\n* 1 RECENT\r\n* FLAGS (\\Seen \\Answered \\Flagged)\r\n\
             * OK [UIDVALIDITY 3857529045] UIDs valid\r\n\
             * OK [UIDNEXT 4392] Predicted next UID\r\n\
             * OK [PERMANENTFLAGS (\\Seen \\Answered \\Flagged \\Deleted)] limited\r\n\
             {TAG} OK [READ-WRITE] SELECT completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let mailbox = connection.select_folder("INBOX", false)?;
        assert_eq!(mailbox.name, "INBOX");
        assert_eq!(mailbox.exists, 4);
        assert_eq!(mailbox.recent, 1);
        assert_eq!(mailbox.uidvalidity, Some(3_857_529_045));
        assert_eq!(mailbox.uidnext, Some(4_392));
        assert_eq!(mailbox.flags, ["\\Seen", "\\Answered", "\\Flagged"]);
        assert!(
            mailbox
                .permanent_flags
                .as_ref()
                .is_some_and(|flags| flags.contains(&"\\Deleted".to_string()))
        );
        assert!(!mailbox.readonly, "SELECT is read-write");
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("SELECT \"INBOX\""),
            "{commands:?}"
        );
        Ok(())
    }

    #[test]
    fn readonly_selects_with_examine_and_the_server_overrules_us() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![
            (
                "EXAMINE",
                "* 2 EXISTS\r\n* 1 RECENT\r\n{TAG} OK [READ-ONLY] EXAMINE completed\r\n",
            ),
            (
                "SELECT",
                "* 9 EXISTS\r\n{TAG} OK [READ-ONLY] SELECT completed\r\n",
            ),
        ]))?;
        let mut connection = server.client()?;
        let examined = connection.select_folder("Junk", true)?;
        assert!(examined.readonly, "EXAMINE is read-only by definition");
        assert_eq!(examined.exists, 2);
        assert_eq!(examined.recent, 1);
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("EXAMINE \"Junk\""),
            "{commands:?}"
        );
        // A read-write SELECT of a mailbox the server will not let us write
        // still has to end up marked read-only.
        let selected = connection.select_folder("Archive", false)?;
        assert!(selected.readonly, "the server's code beats the flag");
        assert_eq!(selected.exists, 9);
        Ok(())
    }

    // Probe 6: v1's criteria are token lists, and IMAPClient prefixes UID.
    // Nothing is truncated: v1's `_ImapClient.search` (`imap_handler.py:24`)
    // returns every UID and `ingest` waters from the whole list (`:299-306`),
    // so the newest ids must survive the wire — `_SEARCH_LIMIT` is sliced off
    // later, inside `search_email` (`:361`).
    #[test]
    fn search_returns_every_id_the_server_lists() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID SEARCH",
            "* SEARCH 101 102 103 104 105 106 107 108 109 110 111 112\r\n\
             {TAG} OK SEARCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let ids = connection.search(&[Search::UidRange {
            first: 101,
            last: None,
        }])?;
        assert_eq!(ids.len(), 12);
        assert_eq!(ids.first().copied(), Some(101));
        assert_eq!(ids.last().copied(), Some(112));
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("UID SEARCH UID 101:*"),
            "{commands:?}"
        );
        Ok(())
    }

    #[test]
    fn an_empty_search_answer_is_no_ids() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID SEARCH",
            "* SEARCH\r\n{TAG} OK SEARCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        assert_eq!(connection.search(&[Search::All])?, Vec::<i64>::new());
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("UID SEARCH ALL"),
            "{commands:?}"
        );
        Ok(())
    }

    // Wire probe 25. Every string below is what IMAPClient 4.3.0 handed
    // `_raw_command_untagged` for that criterion, not what RFC 3501 allows: a token
    // is quoted (`imapclient.py:1924-1940`) only when it holds a space, a `"` or a
    // `\`, or when it is empty, so an address, a one-word subject and a date all go
    // out bare. `Before` is pinned here too, because the capability stage is what
    // finally reaches it.
    #[test]
    fn from_subject_and_unanswered_render_as_imapclient_does() {
        assert_eq!(
            Search::From("plain@x.com".to_string()).to_imap(),
            "FROM plain@x.com"
        );
        assert_eq!(
            Search::From("a b@x.com".to_string()).to_imap(),
            "FROM \"a b@x.com\""
        );
        assert_eq!(Search::From(String::new()).to_imap(), "FROM \"\"");
        assert_eq!(Search::Subject("Q4".to_string()).to_imap(), "SUBJECT Q4");
        assert_eq!(
            Search::Subject("Re: hi (fwd)".to_string()).to_imap(),
            "SUBJECT \"Re: hi (fwd)\""
        );
        assert_eq!(
            Search::Subject("a\"b".to_string()).to_imap(),
            "SUBJECT \"a\\\"b\""
        );
        assert_eq!(
            Search::Subject("a\\b".to_string()).to_imap(),
            "SUBJECT \"a\\\\b\""
        );
        assert_eq!(Search::Unanswered.to_imap(), "UNANSWERED");
        assert_eq!(Search::Since(1_796_083_200).to_imap(), "SINCE 01-Dec-2026");
        assert_eq!(
            Search::Before(1_796_428_800).to_imap(),
            "BEFORE 05-Dec-2026"
        );
    }

    // The whole v1 filter set, in v1's own append order
    // (`imap_handler.py:335-351`), on the socket as one command. `TEXT` is the one
    // token the port quotes where IMAPClient would not — see [`criterion_token`] —
    // and a server reads `TEXT invoice` and `TEXT "invoice"` alike, so the
    // assertion records the port's rendering rather than the oracle's.
    #[test]
    fn v1s_criterion_set_reaches_the_wire_in_v1s_order() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID SEARCH",
            "* SEARCH 7 9\r\n{TAG} OK SEARCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let ids = connection.search(&[
            Search::From("a@b.c".to_string()),
            Search::Subject("Q4 report".to_string()),
            Search::Text("invoice".to_string()),
            Search::Since(1_796_083_200),
            Search::Before(1_796_428_800),
            Search::Unanswered,
        ])?;
        assert_eq!(ids, vec![7, 9]);
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some(
                "UID SEARCH FROM a@b.c SUBJECT \"Q4 report\" TEXT \"invoice\" SINCE 01-Dec-2026 BEFORE 05-Dec-2026 UNANSWERED"
            ),
            "{commands:?}"
        );
        Ok(())
    }

    // IMAPClient does `int(uid) for uid in data[0].split()`
    // (imapclient.py:1180), so a non-numeric id is a ValueError that v1 turns
    // into `{"error": ...}`. Dropping the rest of the line quietly would be a
    // silent difference from the reference.
    #[test]
    fn a_non_numeric_search_id_is_an_error_not_a_skip() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID SEARCH",
            "* SEARCH 7 not-a-number\r\n{TAG} OK SEARCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let outcome = connection.search(&[Search::All]);
        let error = error_of(&outcome);
        assert!(error.contains("not-a-number"), "{error}");
        Ok(())
    }

    // Probe 7 and 19: a FETCH literal's octets sit between two lines, so the
    // `)` that closes the item list arrives after the body. A parser that
    // works line by line loses the body and the closing paren.
    #[test]
    fn fetch_reads_a_literal_that_spans_three_lines() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 11 FETCH (UID 11 FLAGS (\\Seen) RFC822.HEADER {16}\r\n\
             Subject: hello\r\n\
             )\r\n{TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[11], &[FETCH_HEADER])?;
        let result = fetched.get(&11).ok_or_else(|| {
            MailError::Io(format!("keys: {:?}", fetched.keys().collect::<Vec<_>>()))
        })?;
        assert_eq!(result.seq, 11);
        assert_eq!(result.uid, Some(11));
        assert_eq!(item_bytes(result, FETCH_HEADER), b"Subject: hello\r\n");
        assert_eq!(result.flags(), ["\\Seen"]);
        let commands = server.commands();
        assert_eq!(
            commands.last().map(String::as_str),
            Some("UID FETCH 11 (RFC822.HEADER)"),
            "{commands:?}"
        );
        Ok(())
    }

    // Probe 22, shape A — the RFC 3501 trailer: the literal's own CRLF is
    // inside the 13 octets, then the literal is closed by a CRLF of its own and
    // the paren arrives on the next line. imaplib 3.14 reads that CRLF as an
    // empty record and then aborts on the paren
    // (`command: FETCH => unexpected response: b')'`), and IMAPClient 4.3.0
    // propagates the abort; a conformant server stays readable here.
    #[test]
    fn fetch_takes_the_rfc_literal_trailer_imapclient_aborts_on() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 12 FETCH (UID 12 FLAGS (\\Seen) RFC822.HEADER {13}\r\n\
             Subject: hi\r\n\
             \r\n\
             )\r\n{TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[12], &[FETCH_HEADER])?;
        let result = fetched.get(&12).ok_or_else(|| {
            MailError::Io(format!("keys: {:?}", fetched.keys().collect::<Vec<_>>()))
        })?;
        assert_eq!(item_bytes(result, FETCH_HEADER), b"Subject: hi\r\n");
        assert_eq!(result.uid, Some(12));
        Ok(())
    }

    // A server that does not echo a UID has to be keyed on the untagged
    // number, which is the other half of probe 7.
    #[test]
    fn fetch_falls_back_to_the_sequence_number_as_the_key() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 3 FETCH (FLAGS (\\Seen))\r\n* 4 FETCH (UID 41 RFC822.SIZE 99)\r\n\
             {TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[41], &[FETCH_RFC822])?;
        assert_eq!(fetched.keys().copied().collect::<Vec<i64>>(), [3, 41]);
        assert_eq!(fetched[&3].seq, 3);
        assert_eq!(fetched[&41].uid, Some(41));
        assert_eq!(item_bytes(&fetched[&41], "RFC822.SIZE"), b"99");
        Ok(())
    }

    // The nesting of a BODYSTRUCTURE is the payload 3c reads; flattening the
    // levels would destroy the only thing the item is good for.
    #[test]
    fn bodystructure_keeps_its_nesting_and_its_quoted_members() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 12 FETCH (UID 12 BODYSTRUCTURE (\"TEXT\" (\"PLAIN\" (\"CHARSET\" \"US-ASCII\")) NIL))\r\n\
             {TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[12], &[FETCH_BODYSTRUCTURE])?;
        let structure = fetched[&12].item(FETCH_BODYSTRUCTURE).unwrap_or_default();
        assert_eq!(
            std::str::from_utf8(structure).unwrap_or_default(),
            "(\"TEXT\" (\"PLAIN\" (\"CHARSET\" \"US-ASCII\")) NIL)"
        );
        Ok(())
    }

    #[test]
    fn a_section_spec_with_a_header_list_is_one_item() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID FETCH",
            "* 13 FETCH (UID 13 BODY[HEADER.FIELDS (SUBJECT FROM)] {14}\r\n\
             Subject: a\r\n\r\n\
             )\r\n{TAG} OK FETCH completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let fetched = connection.fetch(&[13], &["BODY[HEADER.FIELDS (SUBJECT FROM)]"])?;
        let names = fetched[&13].items.keys().cloned().collect::<Vec<String>>();
        assert_eq!(names, ["BODY[HEADER.FIELDS (SUBJECT FROM)]", "UID"]);
        Ok(())
    }

    // Probe 9 and 16: APPEND announces `{N}`, waits for `+`, then sends the
    // octets. IMAPClient skips the wait under LITERAL+; we never do, so this
    // also works on a server without the extension.
    #[test]
    fn append_announces_the_literal_then_waits() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "APPEND",
            "{TAG} OK [APPENDUID 3857 3955] APPEND completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        connection.append("Drafts", b"Subject: hi", &["\\Draft", "\\Seen"])?;
        let commands = server.commands();
        assert_eq!(
            commands.first().map(String::as_str),
            Some("CAPABILITY"),
            "the probe runs first: {commands:?}"
        );
        assert_eq!(
            commands.get(1).map(String::as_str),
            Some("APPEND \"Drafts\" (\\Draft \\Seen) {11}"),
            "{commands:?}"
        );
        assert_eq!(
            commands.get(2).map(String::as_str),
            Some("literal 11: Subject: hi"),
            "{commands:?}"
        );
        Ok(())
    }

    // Probe 13: set_flags replaces, delete flags with \Deleted, and expunge
    // with ids is the UID form (UIDPLUS) while expunge without them is the
    // whole-mailbox form.
    #[test]
    fn the_write_commands_are_the_three_v1_sends() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(Vec::new()))?;
        let mut connection = server.client()?;
        connection.select_folder("INBOX", false)?;
        connection.set_flags(&[7, 3, 3], &["\\Seen"])?;
        connection.delete_messages(&[7])?;
        connection.expunge(&[7])?;
        connection.expunge(&[])?;
        assert_eq!(
            server.commands(),
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID STORE 3,7 FLAGS (\\Seen)",
                "UID STORE 7 +FLAGS (\\Deleted)",
                "UID EXPUNGE 7",
                "EXPUNGE",
            ]
        );
        Ok(())
    }

    // Probe 9: imaplib recognises a literal only when the *last* whitespace-
    // separated field of the line is `{<digits>}` — `nl[-1][-1:] == b'}'` and
    // then `int(nl[-1][1:])`. A `}` in the middle of a FETCH item list is not a
    // marker, and a trailing field that is not a number is no marker either,
    // where imaplib raises ValueError.
    #[test]
    fn the_literal_marker_lives_at_the_end_of_a_line_only() {
        assert_eq!(literal_marker("* 11 FETCH (UID 11 BODY[] {19}"), Some(19));
        assert_eq!(literal_marker("* 11 FETCH (BODY[] {19} UID 11)"), None);
        assert_eq!(
            literal_marker(r#"* LIST (\HasNoChildren) "/" Drafts"#),
            None
        );
        assert_eq!(literal_marker("* 11 FETCH (X {abc})"), None);
        assert_eq!(literal_marker("{0}"), Some(0));
    }

    // Parentheses inside a quoted field do not nest, and a `\` inside one
    // escapes the next character (probe 15) — the depth a LIST name with a
    // bracket in it depends on.
    #[test]
    fn parentheses_inside_a_quoted_field_do_not_change_the_depth() {
        assert_eq!(line_shape(r#"* LIST (\Noselect) "(" "a(b""#), (0, None));
        assert_eq!(line_shape(r"* 1 FETCH (FLAGS (\Seen))"), (0, None));
        assert_eq!(line_shape("* 11 FETCH (UID 11 BODY[] {19}"), (1, Some(19)));
        assert_eq!(line_shape(r#"* 1 FETCH (X "a\"(b")"#), (0, None));
    }

    // Probes 7 and 19: the octets a `{N}` announced sit between two lines, so
    // the `)` that closes the item list arrives *after* the body. A parser that
    // reads one line at a time loses both the tail of the list and the body.
    #[test]
    fn a_literal_in_the_middle_of_a_fetch_list_keeps_the_list_open() -> Result<(), MailError> {
        let pieces = [
            Piece::Line("* 11 FETCH (UID 11 BODY[] {9}".to_string()),
            Piece::Literal(b"raw\nbytes".to_vec()),
            Piece::Line(")".to_string()),
        ];
        let Some(result) = parse_fetch(&pieces)? else {
            return Err(MailError::Io("the FETCH line was not read".to_string()));
        };
        assert_eq!(result.seq, 11);
        assert_eq!(result.uid, Some(11));
        assert_eq!(
            result.item("BODY[]").unwrap_or_default(),
            &b"raw\nbytes"[..]
        );
        Ok(())
    }

    // Probe 8: IMAPClient hands ENVELOPE back as a tuple; the port keeps the
    // parenthesised form with its nesting and its quoted members intact, which
    // is the only shape 3b could read anything out of.
    #[test]
    fn an_envelope_keeps_its_nested_address_groups() -> Result<(), MailError> {
        let pieces = [Piece::Line(
            r#"* 5 FETCH (UID 51 ENVELOPE ("01 Dec 2026" "Re: Hi" (("a" NIL "ex.com" "bob"))))"#
                .to_string(),
        )];
        let Some(result) = parse_fetch(&pieces)? else {
            return Err(MailError::Io("the FETCH line was not read".to_string()));
        };
        assert_eq!(
            result.item("ENVELOPE").unwrap_or_default(),
            &br#"("01 Dec 2026" "Re: Hi" (("a" NIL "ex.com" "bob")))"#[..]
        );
        Ok(())
    }

    // Probe 15, the three forms a real server mixes into one LIST answer: a
    // quoted name unescapes `\\` and `\"`, a literal name is the octets as
    // sent, and a `NIL` delimiter is no delimiter.
    #[test]
    fn list_names_unescape_when_quoted_and_not_when_literal() -> Result<(), MailError> {
        let quoted = [Piece::Line(
            r#"* LIST (\HasChildren) "/" "A\\B""#.to_string(),
        )];
        let Some(folder) = parse_list(&quoted)? else {
            return Err(MailError::Io("the LIST line was not read".to_string()));
        };
        assert_eq!(folder.flags, ["\\HasChildren"]);
        assert_eq!(folder.delimiter.as_deref(), Some("/"));
        assert_eq!(folder.name, r"A\B", "the backslash escapes the next char");

        let literal = [
            Piece::Line(r#"* LIST (\Junk) "/" {7}"#.to_string()),
            Piece::Literal(b"Foo\\Bar".to_vec()),
        ];
        let Some(folder) = parse_list(&literal)? else {
            return Err(MailError::Io("the LIST line was not read".to_string()));
        };
        assert_eq!(folder.name, r"Foo\Bar", "a literal name carries no escapes");

        let nil = [Piece::Line(r"* LIST (\Noselect) NIL Archive".to_string())];
        let Some(folder) = parse_list(&nil)? else {
            return Err(MailError::Io("the LIST line was not read".to_string()));
        };
        assert_eq!(folder.delimiter, None);
        assert_eq!(folder.name, "Archive");
        Ok(())
    }

    // Probe 6: `* SEARCH` ids are ints — IMAPClient does
    // `int(uid) for uid in data[0].split()` (`imapclient.py:1180`), so a stray
    // word is a CPython ValueError, not a dropped id.
    #[test]
    fn search_ids_are_numbers_or_an_error() {
        assert_eq!(parse_search_ids(" 1 2 3 ").unwrap_or_default(), [1, 2, 3]);
        assert_eq!(parse_search_ids("").unwrap_or_default(), Vec::<i64>::new());
        let failure = parse_search_ids("1 2 SPAM")
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            failure.contains("SPAM"),
            "the bad id has to be named: {failure}"
        );
    }

    // The response codes v1's servers actually send: `[READ-ONLY]` with no
    // parameters, `[UIDVALIDITY 3857529045]` with one, `[PERMANENTFLAGS -
    // (\\Deleted \\*)]` with a list, and text that is not a code at all.
    #[test]
    fn a_response_code_splits_from_its_parameters() {
        assert_eq!(response_code("[READ-ONLY]"), Some(("READ-ONLY", "")));
        assert_eq!(
            response_code("[UIDVALIDITY 3857529045]"),
            Some(("UIDVALIDITY", "3857529045"))
        );
        assert_eq!(
            response_code(r"[PERMANENTFLAGS (\Deleted \*)]"),
            Some(("PERMANENTFLAGS", r"(\Deleted \*)"))
        );
        assert_eq!(
            response_code("[CAPABILITY IMAP4rev1"),
            None,
            "unclosed is not a code"
        );
        assert_eq!(response_code("Mailbox doesn't exist"), None);
    }

    // Probe 3: imaplib matches with `tagre`, so only the command's own tag is
    // its completion, and a NO carries the server's code plus its text — which
    // is the string v1 ends up printing.
    #[test]
    fn a_completion_needs_its_own_tag() -> Result<(), MailError> {
        assert!(
            parse_completion("OBLG3", "OBLG4 OK someone else's command").is_none(),
            "another tag is not our answer"
        );
        let Some(completion) =
            parse_completion("OBLG3", "OBLG3 NO [TRYCREATE] Mailbox doesn't exist: Junk")
        else {
            return Err(MailError::Io(
                "the completion line was not read".to_string(),
            ));
        };
        assert_eq!(completion.status, Status::No);
        assert_eq!(
            completion.code.as_ref().map(|(code, _)| code.as_str()),
            Some("TRYCREATE")
        );
        assert_eq!(
            completion.rendered(),
            "[TRYCREATE] Mailbox doesn't exist: Junk"
        );
        let failure = completion
            .checked("copy")
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert_eq!(
            failure,
            "copy failed: [TRYCREATE] Mailbox doesn't exist: Junk"
        );
        Ok(())
    }

    // Probe 11: imaplib tolerates a bare LF while reading a line but aborts a
    // completion that is not CRLF-terminated; both are understood here, which
    // is the deliberate forgiveness this port records.
    #[test]
    fn crlf_and_bare_lf_are_both_stripped() {
        assert_eq!(body_of("* SEARCH 1 2\r\n"), "* SEARCH 1 2");
        assert_eq!(body_of("* SEARCH 1 2\n"), "* SEARCH 1 2");
        assert_eq!(
            body_of("* SEARCH 1 2"),
            "* SEARCH 1 2",
            "no terminator is not fatal"
        );
    }

    // The same tolerance end to end: a server that answers with bare LF still
    // gets its SEARCH read and its completion matched.
    #[test]
    fn a_server_that_sends_bare_lf_is_understood() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "UID SEARCH",
            "* SEARCH 41 42\n{TAG} OK SEARCH completed\n",
        )]))?;
        let mut connection = server.client()?;
        let ids = connection.search(&[Search::UidRange {
            first: 40,
            last: None,
        }])?;
        assert_eq!(ids, [41, 42]);
        Ok(())
    }

    // Probe 12, with the values CPython produced: `imaplib.Time2Internaldate-
    // (datetime.fromtimestamp(1_765_000_000, timezone.utc))` answered
    // `"06-Dec-2025 05:46:40 +0000"`, and `%d-%b-%Y` of the same instant is
    // `06-Dec-2025`. The offset is applied, so `17:22:33 +0100` stands for
    // 16:22:33 UTC and the epoch is 1_796_919_753, not the naive 17:22:33.
    // `10-Xyz-2026` and `32-Dec-2026` are a ValueError in
    // CPython, so `None` here rather than a clamped date.
    #[test]
    fn dates_round_trip_through_the_imap_grammar() {
        assert_eq!(imap_date(1_765_000_000), "06-Dec-2025");
        assert_eq!(imap_date(1_577_836_800), "01-Jan-2020");
        assert_eq!(imap_date(0), "01-Jan-1970");
        assert_eq!(imap_date(1_796_919_753), "10-Dec-2026");
        assert_eq!(
            parse_internaldate("\"06-Dec-2025 05:46:40 +0000\""),
            Some(1_765_000_000)
        );
        assert_eq!(
            parse_internaldate("10-Dec-2026 17:22:33 +0100"),
            Some(1_796_919_753)
        );
        assert_eq!(
            parse_internaldate("17-Nov-2024 09:00:00 -0500"),
            Some(1_731_852_000)
        );
        assert_eq!(parse_internaldate("10-Xyz-2026 17:22:33 +0100"), None);
        assert_eq!(parse_internaldate("32-Dec-2026 17:22:33 +0100"), None);
        assert_eq!(parse_internaldate("30-Feb-2026 17:22:33 +0100"), None);
        assert_eq!(parse_internaldate("29-Feb-2025 17:22:33 +0100"), None);
        assert_eq!(
            parse_internaldate("29-Feb-2024 17:22:33 +0100"),
            Some(1_709_223_753),
            "the leap day is real in a leap year"
        );
        assert_eq!(parse_internaldate("00-Dec-2026 17:22:33 +0100"), None);
        assert_eq!(parse_internaldate("1-Dec-2026 17:22:33 +0100"), None);
        assert_eq!(parse_internaldate("01-Dec-2026 25:22:33 +0100"), None);
        assert_eq!(parse_internaldate("01-Dec-2026 09:60:33 +0100"), None);
        assert_eq!(parse_internaldate("01-Dec-2026 09:00:60 +0100"), None);
        assert_eq!(parse_internaldate(""), None);
    }

    // Probe 3: imaplib's `Int2AP` maps each base-4 digit of the seed to a
    // letter. Probed: 4096 → `BAAA`, 5000 → `BDII`, 65535 → `PPPP`, and the
    // digit mask is 0xF, so 4097 → `BAAB` and 65534 → `PPPO`.
    #[test]
    fn a_tag_prefix_is_four_letters_from_the_seed() {
        assert_eq!(int2ap(4096), "BAAA");
        assert_eq!(int2ap(5000), "BDII");
        assert_eq!(int2ap(65535), "PPPP");
        assert_eq!(int2ap(4097), "BAAB");
        assert_eq!(int2ap(65534), "PPPO");
    }

    // Probe 14: v1 discovers a missing `UID MOVE` by catching the server's NO
    // at the call site (`imap_handler.py:560-565`). The capability probe makes
    // the same decision before the first byte is written; the fallback is the
    // same three commands v1 sends.
    #[test]
    fn uid_move_is_used_only_when_the_server_advertises_it() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            capabilities: "IMAP4rev1 MOVE UIDPLUS",
            ..Script::new(Vec::new())
        })?;
        let mut connection = server.client()?;
        connection.select_folder("INBOX", false)?;
        connection.move_messages(&[99], "Junk")?;
        assert_eq!(
            server.commands(),
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 99 \"Junk\""]
        );
        Ok(())
    }

    // See [`uid_move_is_used_only_when_the_server_advertises_it`]: without the
    // capability the mailbox name still goes out quoted, because a folder
    // called `Junk Mail` is legal (probe 15).
    #[test]
    fn a_move_without_the_capability_is_copy_then_delete_then_expunge() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(Vec::new()))?;
        let mut connection = server.client()?;
        connection.select_folder("INBOX", false)?;
        connection.move_messages(&[99], "Junk Mail")?;
        assert_eq!(
            server.commands(),
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID COPY 99 \"Junk Mail\"",
                "UID STORE 99 +FLAGS (\\Deleted)",
                "UID EXPUNGE 99",
            ]
        );
        Ok(())
    }

    // Probe 15 end to end: one LIST answer mixing a quoted name, a literal name
    // and a NIL delimiter, which is what Dovecot and Gmail actually send.
    #[test]
    fn list_folders_reads_quoted_literal_and_nil_forms() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "LIST",
            "* LIST (\\HasChildren) \"/\" \"INBOX\"\r\n\
             * LIST (\\Junk) \"/\" {7}\r\n\
             Foo\\Bar\r\n\
             * LIST (\\Noselect) NIL Archive\r\n\
             {TAG} OK LIST completed\r\n",
        )]))?;
        let mut connection = server.client()?;
        let folders = connection.list_folders()?;
        assert_eq!(folders.len(), 3, "{folders:?}");
        assert_eq!(folders[0].name, "INBOX");
        assert_eq!(folders[1].name, r"Foo\Bar");
        assert_eq!(folders[1].flags, ["\\Junk"]);
        assert_eq!(folders[2].delimiter, None);
        assert_eq!(
            server.commands().last().map(String::as_str),
            Some("LIST \"\" \"*\"")
        );
        Ok(())
    }

    // Probe 20: an untagged `* BYE` is remembered and poisons the next command
    // with the BYE text as its message — the text v1 prints as str(exc).
    #[test]
    fn a_bye_from_the_server_poisons_the_next_command() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![(
            "LOGIN",
            "* BYE server going down\r\n{TAG} NO refused\r\n",
        )]))?;
        let mut connection = server.client()?;
        let failure = error_of(&connection.login("us", "pw"));
        assert_eq!(failure, "server going down", "the BYE text is the message");
        let failure = error_of(&connection.select_folder("INBOX", false));
        assert_eq!(
            failure, "server going down",
            "and it outlives the command that saw it"
        );
        Ok(())
    }

    // Probe 20: for LOGOUT the `* BYE` is the answer, not a fault, and no
    // tagged completion has to follow it — which is how real servers end the
    // conversation, and why `logout()` in a `finally` must not report an error.
    #[test]
    fn logout_takes_the_bye_as_its_answer() -> Result<(), MailError> {
        let server = FakeServer::start(Script::new(vec![("LOGOUT", "* BYE clearing out\r\n")]))?;
        let mut connection = server.client()?;
        connection.logout()?;
        assert_eq!(
            server.commands().last().map(String::as_str),
            Some("LOGOUT"),
            "the command still goes out"
        );
        Ok(())
    }

    // A stalled server must not hang a turn: v1's timeout is a socket timeout
    // (probe 4) and here it is one timeout on the dial and on every read and
    // write, so a silent server ends the turn with a named fault.
    #[test]
    fn a_stalled_server_fails_on_the_timeout() -> Result<(), MailError> {
        let server = FakeServer::start(Script {
            silent: true,
            ..Script::new(Vec::new())
        })?;
        let failure = error_of(&server.client_with(Duration::from_millis(200)));
        assert!(failure.contains("no answer within"), "{failure}");
        Ok(())
    }
}
