//! The MIME reading half of the IMAP lane — v1
//! `backend/capabilities/mail_capability/imap_handler.py:91-231`, the part of that module
//! that needs no connection: header decoding, the body walk, attachment discovery and
//! attachment extraction, plus v1 `backend/services/filename_utils.py:24` `safe_filename`.
//!
//! # Why this is hand-rolled (ladder: native → crate → build)
//!
//! `rust/plan/code-style.md` puts a crate ahead of building one, but there is no crate to
//! put here. `Cargo.lock` carries no MIME parser: `mail-builder` 2.0.1 is in the graph and
//! was measured, and its source is `encoders/`, `headers/`, `mime.rs`, `writer.rs` only —
//! it writes messages and cannot read one. Adding a parser crate was refused outright for
//! this lane, so [`Part::from_wire`] below is the multipart walk, written against the reference
//! implementation rather than against RFC 2047, exactly as [`super::dav`] writes its XML
//! against the `caldav` library instead of against RFC 4791.
//!
//! Reuse that does exist: the folding rule (`unfold`) comes from [`super::lines`], the one
//! place RFC 5322 continuation lines are already split, and the extension guess for
//! v1 `imap_handler.py:216` comes from [`super::mime_names::extension_for`].
//!
//! # What is here
//!
//! * [`parse_headers`] (`imap_handler.py:104`) — the header block of a fetched message as the
//!   JSON the IMAP lane returns, keys unchanged from v1.
//! * [`Part`] and [`Part::from_wire`] — one MIME entity read off its own wire bytes, with the
//!   header block unfolded by [`unfold_field_lines`], the boundary walk of a `multipart/*` and
//!   the inner entity of a `message/rfc822`; [`walk_parts`] is v1's `msg.walk()`.
//!
//!   The unfolding is here rather than the package's own [`super::lines::unfold`] on purpose.
//!   That one implements vCard and iCalendar folding (RFC 6350 §3.1, RFC 5545 §3.4), where the
//!   whitespace opening a continuation line is *not* content and is dropped; RFC 5322 §2.2.3
//!   keeps it. Probed: CPython reads `X-Long: one\r\n  two` as `one  two` and
//!   `Subject: =?utf-8?Q?caf=C3=A9?=\r\n =20morning` as `café =20morning`, and that one space is
//!   the difference between two encoded-words and one malformed word. Every other part of the
//!   header reading still sits on `lines.rs` primitives where they fit; the fold is the one
//!   place the two grammars disagree.
//! * [`extract_body`] (`imap_handler.py:152`), [`attachment_meta`] (`:178`) and
//!   [`extract_attachments`] (`:192`) with v1's collision rule, plus `_is_attachment` (`:136`)
//!   as [`Part::is_attachment`] and `_part_payload_bytes` (`:170`) as [`Part::payload_bytes`].
//! * [`safe_date`] (`:96`) and [`parse_addr`] (`:107`'s `email.utils.parseaddr` call) — the two
//!   stdlib helpers v1 reaches for besides the parser itself; `_hdr` (`:91`) is [`header_of`].
//! * [`safe_filename`] (v1 `services/filename_utils.py:23`) — `grep -rn safe_filename rust/src`
//!   found no existing port, so it is written here, together with the `werkzeug.utils`
//!   `secure_filename` it wraps and the `os.path.splitext` its cap depends on.
//!
//! # What is NOT here, and where it goes
//!
//! * `_bodystructure_has_attachments` (`imap_handler.py:121`) — it walks an `imapclient`
//!   `BODYSTRUCTURE` tuple, which is protocol output, not message bytes. Stage 3b.
//! * `class ImapHandler` (`imap_handler.py:265`) — every method holds a live connection:
//!   `open_client`, `ingest`, `understand`, `search`, `read_email`, `download_attachments`,
//!   `draft_email`, `send_email`, `manage_email`. Stage 3b, behind the `ImapMail` seam.
//! * `SmtpCreds` (`imap_handler.py:38`) and `build_outgoing_message` (`imap_handler.py:234`)
//!   — outgoing mail is the SMTP/draft stage. `build_message` is what `mail::Email` and
//!   `mail-builder`'s `Email::to_mime()` will cover; the `mimetypes.guess_type(path)` call at
//!   `imap_handler.py:251` reads a *file path*, which is a different call from
//!   `guess_extension(content_type)` and belongs there too.
//! * `_find_folder`, `_find_spam_folder`, `_find_drafts_folder`, `_imap_date`
//!   (`imap_handler.py:67-89`) — folder listing and search-criteria formatting, 3b.
//! * Two RFC 2231 shapes are **not** closed, both probed (probe n) and both vanishingly rare
//!   in real mail: a header that mixes a continuation series with a single-form `name*=`
//!   (`filename*0*=UTF-8''A; filename*=UTF-8''Z; filename*1*=B`), where CPython interleaves the
//!   three into one value `AZB` and this answers `AB`; and a mixed series whose chunk names
//!   disagree about the trailing `*`, where the extended chunks are percent-decoded and the
//!   others are not.
//! * [`safe_filename`] is v1 `services/filename_utils.py`, which wraps
//!   `werkzeug.utils.secure_filename`. It is placed here because the mail lane is the only
//!   caller in this stage; the upload lane (`api/endpoints/threads.py`,
//!   `services/file_parser_service.py` in v1) will want it too, so hoisting it to a shared
//!   helper is a later pass.
//!
//! # Probes
//!
//! Every semantic below was measured against CPython 3.11.14 (`requires-python = ">=3.11"`,
//! `backend/pyproject.toml:5`) and re-measured against 3.14.6: the date, address, header and
//! MIME probes agree between the two except for exception *messages*, so no drift to gate.
//!
//! **a)** Header decoding (`email.policy.default`, `str(msg["Subject"])`):
//! - `=?utf-8?q?Caf=C3=A9_Morning?=` → `Café Morning`; `=?utf-8?b?TGFjdGdld29jaGhl?= ` →
//!   `Lactgewochhe ` (trailing space kept). `policy.compat32` returns the raw
//!   encoded-word text, so the decode is a `policy.default` behaviour and v1 uses
//!   `policy.default` (`imap_handler.py:106`).
//! - A *valid* encoded-word whose text needs no escaping (`=?utf-8?q?broken?=`) decodes to
//!   `broken`. A *malformed* one stays literal: no closing `?=` (`=?utf-8?b?YWJj`), an
//!   unknown encoding letter (`=?utf-8?x?abc?=`), a `?` inside the text
//!   (`=?utf-8?q?a?b?=`), an empty encoding (`=?utf-8??x?=`).
//! - An unknown charset decodes as **utf-8 with replacement**: `=?nope?q?caf=C3=A9?=` →
//!   `café`, and `=?unknown-8bit?q?caf=C3=A9?=` → `café`. A *decode failure* keeps the
//!   word literal: `=?utf-16?b?YQBi?=` (odd byte count) → literal, while
//!   `=?utf-16?b?KgA3AD8A?=` → `*7?`.
//! - A folded header loses the CRLF and keeps the continuation whitespace verbatim:
//!   `one\r\n two` → `one two`, `one\r\n  two` → `one  two`, `one\r\n\ttwo` → `one\ttwo`,
//!   `one\r\n \r\n two` → `one  two`. Leading whitespace of the value is stripped
//!   (`Subject:    lead` → `lead`), trailing whitespace is not (`trail   ` → `trail   `).
//!   Whitespace *between two encoded-words* is dropped (RFC 2047 §2):
//!   `=?utf-8?q?one?=\r\n =?utf-8?q?two?=` → `onetwo`, `=b?=  =?utf-8?q?d?=` → `bd`, but
//!   `a =?utf-8?q?b?= c` → `a b c`.
//! - Header names are matched case-insensitively and `get` takes the first of a
//!   duplicate; `"List-Unsubscribe" in msg` is the presence test v1 uses
//!   (`imap_handler.py:117`).
//!
//! **b)** `email.utils.parseaddr`: `"Name <a@b.c>"` → `("Name", "a@b.c")`; bare `a@b.c` →
//!   `("", "a@b.c")`; `"A <a@b.c>, B <c@d.e>"` → `("", "")` — `parseaddr` returns
//!   `("", "")` when the field parses to zero addresses *or to more than one*
//!   (`email/utils.py`: `if not addrs or len(addrs) > 1`), so a multi-address `From` yields
//!   two empty strings in v1; `"Doe, J." <a@b.c>` → `("Doe, J.", "a@b.c")` (quoted) but
//!   unquoted `Doe, J. <a@b.c>` → `("", "")`. Also probed: `a@b.c (Name)` → `("Name",
//!   "a@b.c")` (a comment *is* the display name), `plain text only` → `("", "plain")`,
//!   `a@b.c;` → `("", "")`, `a@b.c <>` → `("", "")`, `From: a@b.c` → `("", "a@b.c")`
//!   (group syntax), and unbalanced parentheses blank the field before parsing
//!   (`_pre_parse_validation`), so `a@b.c)` → `("", "")`.
//!
//! **c)** `parsedate_to_datetime`: a bogus `Date` raises `ValueError` (v1 catches it → `""`,
//!   `imap_handler.py:96-102`); `Mon, 10 Dec 2026 11:08:00` with no zone is naive, so
//!   `.isoformat()` has no offset; `... 11:08:00 CET` is *also* naive — only `UT/UTC/GMT/Z`,
//!   `AST/ADT/EST/EDT/CST/CDT/MST/MDT/PST/PDT` are in `_timezones`, and an unknown zone name
//!   leaves the offset `None`. `+0000` → `+00:00` but `-0000` → naive. Two-digit years:
//!   `26` → 2026, `99` → 1999, `70` → 1970. An offset is read as an *integer*, so `+010` →
//!   `+00:10` and `+01:00` (with the colon) is not matched as a zone at all → naive.
//!   Out-of-range fields raise: `29 Feb 2023`, hour `25`.
//!
//! **d)** `msg.walk()` on `multipart/mixed > multipart/alternative` yields
//!   mixed, alternative, text/plain, text/html, then the pdf part — parent first, children
//!   in file order, which is [`Component::walk`](super::lines)'s order too. `extract_body`
//!   keeps `text/plain` and drops `text/html` (`imap_handler.py:155-161`), and joins the
//!   kept parts with `"\n"`.
//!
//! **e)** `get_payload(decode=True)`: `base64` → decoded, and a broken alphabet
//!   (`not base64!!`) returns the **undecoded payload**; `quoted-printable` → decoded, `=`
//!   at end of line is a soft break and the terminator goes with it, `=zz` stays literal;
//!   `7bit`/`8bit`/`binary`/unknown CTE → the payload untouched. `message/rfc822` returns
//!   `None`, so v1 serialises the inner message instead (`imap_handler.py:164-174`).
//!   `is_attachment()` is `Content-Disposition == "attachment"` only: a part with `name=`
//!   and no disposition is *not* `is_attachment`, and v1's `_is_attachment`
//!   (`imap_handler.py:140-148`) adds the `get_filename() and not multipart` clause, which
//!   is what makes `text/plain; name="note.txt"` an attachment and therefore *not* body.
//!
//! **f)** `os.path.splitext`: `noext` → `("noext", "")`, `.gitignore` → `(".gitignore", "")`
//!   (leading dots never start an extension), `a.tar.gz` → `("a.tar", ".gz")`, `a.` →
//!   `("a", ".")`. v1's collision counter therefore splits `a.tar.gz` at the **last** dot,
//!   while [`super::mime_names`] deliberately maps only the last extension — the two are
//!   different tables and neither is wrong here.
//!
//! **g)** `safe_filename` (i.e. `werkzeug.utils.secure_filename` then the 255 cap, probed with
//!   werkzeug installed in a throwaway venv): `Café report.pdf` → `Cafe_report.pdf`
//!   (NFKD, then `encode("ascii", "ignore")`), `../../etc/passwd` → `etc_passwd`, `..` →
//!   `""`, `""` → `""`, `....` → `""`, `日本語.pdf` → `pdf`, `!@#$.pdf` → `pdf`,
//!   `  spaces  ` → `spaces`, `a\tb` → `a_b`, `\x00null` → `null`, `--x--` → `--x--`,
//!   `con`/`CON` → unchanged (werkzeug 3 dropped the Windows-device rule).

//!
//! **h)** `Message.get_content()` (v1 `imap_handler.py:199`) decodes transfer encoding and charset
//!   together: `windows-1252` + `base64` of `joe was\xec` → `joe wasì`, `iso-8859-1` +
//!   `base64` of `caf\xe9` → `café`. A part with no `charset=` is read as `us-ascii`, see
//!   probe o, and **keeps its trailing CRLF** (`b'hi\r\n'`), while a child of a multipart does
//!   not (`b'plain body'` — the break before a boundary line belongs to the delimiter). An
//!   unknown charset (`x-nope`, `unknown-8bit`) raises `LookupError`, so `extract_body` raises
//!   and v1's caller turns it into an error string; on a `multipart/*` it raises
//!   `KeyError: 'multipart/mixed'`, so only text parts may be read. `format=flowed` bodies are
//!   un-flowed by `get_content()` and are not here.
//!
//! **i)** `Message.get_content_disposition()` keeps RFC 822 comments (`ATTACHMENT(x)` →
//!   `attachment(x)`), but `is_attachment()` reads the header object's `content_disposition`,
//!   which drops them. Probed `is_attachment()` answers: `Attachment` true,
//!   `attachment; filename=x` true, `inline` false, `ATTACHMENT(x)` **true**,
//!   `attachment (note); filename=z` true.
//!
//! **j)** `get_filename()` (`email/message.py:566`) is the Content-Disposition `filename` parameter
//!   **then** the Content-Type `name` parameter and nothing else: Content-Type
//!   `filename=ctf.pdf` with Content-Disposition `name=cdn` answers `None`. Parameter names are
//!   case-insensitive (`NAME=` answers), quoted strings hold separators (`name="a;b.txt"` →
//!   `a;b.txt`), and the single-form RFC 2231 `name*=UTF-8''caf%C3%A9.pdf` → `café.pdf`.
//!
//! **k)** The `base64` payload path strips line breaks first (`message.py:317`) and then runs
//!   `email._encoded_words.decode_b`: `not base64!!` (nine alphabet characters, 1 mod 4) comes
//!   back **undecoded**, `!!!!` → `b''`, `SGVsbG8= ` → `Hello`. A `message/rfc822` part is a
//!   container: `is_multipart()` true, `get_payload(decode=True)` `None`,
//!   `get_payload()[0].as_bytes()` the inner message re-serialised (`b'Subject: n1\n\nnested'`)
//!   — the size `_part_payload_bytes` reports. An empty segment between two boundary lines
//!   walks as `text/plain` with payload `b''`.
//!
//! **l)** `parsedate_to_datetime` extras: `10 Dec 2026 11:08 GMT` (no seconds) →
//!   `2026-12-10T11:08:00+00:00`; a leading `Date: ` raises; `+1345` → `+13:45`; `+9999` raises
//!   (an offset must be strictly inside ±24h) so the answer is `""`; `11:08:60` raises; the zone
//!   table is matched case-insensitively (`GmT` → `+00:00`) and holds only `UT/UTC/GMT/Z` and
//!   the ten US names — no `CET`, no `BST`, no `NST` (probed against `_timezones`, 3.11 = 3.14).
//!
//! **m)** werkzeug's folding, probed against it: `straße.pdf` → `strae.pdf` and `Øre.pdf` →
//!   `re.pdf` (ß and Ø have no decomposition, so they are *dropped*, not folded),
//!   `ąŻ.pdf` → `aZ.pdf`, `İstanbul.pdf` → `Istanbul.pdf`, `Ångström.pdf` → `Angstrom.pdf`,
//!   `ﬁle.pdf` → `file.pdf`, Greek and Cyrillic names collapse to the extension alone. The
//!   compatibility forms `Ⅻ.pdf` → `XII.pdf`, `½.pdf` → `12.pdf`, `™.pdf` → `TM.pdf` are the
//!   divergence [`fold_to_ascii`] records.
//!
//! **n)** RFC 2231 parameters, read off `policy=email.policy.default` — under that policy the header
//!   is re-serialised by `email/_header_value_parser.py` before `Message.get_param` sees it, so
//!   `get_params` is not the oracle, `get_filename()` is. Probed (p45, p46, p47):
//!   `get_param` answers the **first** match in wire order and a continuation series counts as
//!   one entry at its first chunk — `filename=x.pdf; filename*0*=UTF-8''B.pdf` → `x.pdf` while
//!   the reverse → `B`, and `filename*0*=UTF-8''B; other=x; filename*1*=C` → `BC`. Chunks order
//!   by index (`*2*,*0*,*1*` → `ABC`), a gap is open (`*0*,*2*` → `AC`), a repeated index keeps
//!   both in wire order (`*0*=A; *0*=Z; *1*=B` → `AZB`), leading zeros do not move a chunk
//!   (`*0*,*01*` → `AB`), and the index has no upper bound (`*99999999999999999999*` → `A`), so
//!   it is held as text. A non-digit index is not a chunk (`*+1*`, `*1x*` are other parameters).
//!   Chunk 0 must spell `charset''value`: `''x` → `x`, `UTF-8''` contributes nothing, a language
//!   tag kills the chunk (`UTF-8'en''B` → dropped), so does a charset with `*` or a space
//!   (`*UTF-8''`, `a b''`, `a*b''`), while `%20''`, `9''`, `a_b''`, `a~b''` survive; a chunk 0
//!   that spells none of this contributes **nothing**, not even its own text
//!   (`filename*0*=B; filename*1*=C` → `C`). Chunk names without the trailing `*` are not
//!   percent-encoded at all (`filename*0=B; filename*1=C` → `BC`). Bytes join before they are
//!   decoded, so a half-escape is not stitched (`*0*=UTF-8''caf%C3; *1*=A9.pdf` →
//!   `caf\u{FFFD}A9.pdf`). A declared charset names a codec (`iso-8859-1''caf%E9` → `café`,
//!   `utf-16''%00%61` → `愀`) or, with no codec here, the bytes are utf-8 with replacement
//!   (`xyz-9''caf%E9` → `caf\u{FFFD}`, `xyz-9''caf%C3%A9` → `café`); CPython itself raises
//!   `UnicodeDecodeError` for some codecs (`utf-7''A%2Bw-,`), which is a recorded divergence.
//!   A single-form value with no `'` is literal (`filename*=B.pdf` → `B.pdf`), and one with a
//!   `'` but no valid `charset''` prefix is dropped whole — `filename*=UTF-8'B` and
//!   `filename*=*UTF-8''B.pdf` both leave the header as plain `attachment;` and
//!   `get_filename()` → `None`.
//!
//! **o)** The charset of a text part: `get_content_charset()` answers `None` for a `text/plain` part
//!   with no `charset=` (there is no `us-ascii` fallback in *that* method), but
//!   `get_text_content` decodes with `msg.get_charset() or DEFAULT_CHARSET` and
//!   `DEFAULT_CHARSET` is `us-ascii` (`email/contentmanager.py:59`). So a `text/plain` part with
//!   no `charset=` and a base64 body of `c3 a9` answers `caf\u{FFFD}\u{FFFD}`, **not** `café`;
//!   with `charset=utf-8` it answers `café`. An empty charset (`charset=""`) and an unknown one
//!   (`unknown-8bit`, `x-nope`) both raise `LookupError: unknown encoding: …`.
//!
//! **p)** `get_filename()` with an empty parameter: `Content-Disposition: attachment; filename=""`
//!   answers `''` — a value, so the Content-Type `name` fallback is never reached — and
//!   `Content-Disposition: attachment` with `Content-Type: application/pdf; name=x.txt` answers
//!   `x.txt`. v1 turns a falsy answer into `attachment_{n}` (`imap_handler.py:181`, `:212`), so
//!   [`Part::filename`] maps `""` to `None` and the difference is invisible downstream.

use std::collections::HashSet;
use std::path::Path;

use serde_json::{Map, Value};

use super::mime_names::extension_for;

/// v1 `imap_handler.py:209` — the cap `safe_filename` holds a name to.
const MAX_FILENAME_LEN: usize = 255;

/// Why a MIME read fails. v1 lets these travel as exceptions and the caller turns one into
/// `{"error": str(exc)}` (`imap_handler.py:424-426`, `:449-451`), so the Rust port keeps
/// them as a result the 3b handler can render the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailError {
    /// v1 `get_content()` raises `LookupError` for a charset Python has no codec for, which
    /// loses the whole body of the mail. The codecs below are the Western set mail actually
    /// carries; anything else is reported rather than guessed at.
    UnknownCharset(String),
    /// `extract_attachments` writes (`imap_handler.py:227-229`); a failed `makedirs`,
    /// `listdir` or `open` is v1's `OSError`.
    Io(String),
}

impl std::fmt::Display for MailError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownCharset(charset) => write!(out, "unknown encoding: {charset}"),
            Self::Io(reason) => write!(out, "{reason}"),
        }
    }
}

impl std::error::Error for MailError {}

impl From<std::io::Error> for MailError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// The charsets v1 gets from Python's codec registry. Anything else is
/// [`MailError::UnknownCharset`] for a body — v1's `LookupError` — and utf-8 for a header
/// encoded-word, which is what CPython does there (probe a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    Utf8,
    Ascii,
    Latin1,
    Cp1252,
    Latin15,
    Utf16,
    Utf16Le,
    Utf16Be,
}

/// Python normalises a codec name (lower-case, `-` and `.` to `_`) and resolves aliases;
/// these are the aliases a `charset=` parameter is seen with.
fn codec_for(charset: &str) -> Option<Codec> {
    let name: String = charset
        .trim()
        .chars()
        .map(|ch| {
            if ch == '-' || ch == '.' {
                '_'
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect();
    match name.as_str() {
        "utf_8" | "utf8" | "utf_8_utf_8" => Some(Codec::Utf8),
        "us_ascii" | "ascii" | "us_ascii_" | "ansi_x3_4_1968" => Some(Codec::Ascii),
        "iso_8859_1" | "latin_1" | "latin1" | "l1" | "8859" | "iso8859_1" | "cp819" => {
            Some(Codec::Latin1)
        }
        "windows_1252" | "cp1252" | "1252" | "ms_ee" => Some(Codec::Cp1252),
        "iso_8859_15" | "latin_9" | "latin9" | "l9" | "iso_8859_15_0" => Some(Codec::Latin15),
        "utf_16" | "utf16" | "u16" | "utf_16_utf_16" => Some(Codec::Utf16),
        "utf_16_le" | "utf16_le" | "utf_16le" | "utf16le" | "unicodele" => Some(Codec::Utf16Le),
        "utf_16_be" | "utf16_be" | "utf_16be" | "utf16be" => Some(Codec::Utf16Be),
        _ => None,
    }
}

/// `cp1252` is Latin-1 except in `0x80..=0x9F`, where five slots are undefined in the
/// codepage; Python raises there and `errors="replace"` turns them into U+FFFD.
const CP1252_C1: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// `iso-8859-15` is Latin-1 with eight slots swapped for the euro and the S/Z/caron pair.
const LATIN15_C1: [(u8, char); 8] = [
    (0xA4, '\u{20AC}'),
    (0xA6, '\u{0160}'),
    (0xA8, '\u{0161}'),
    (0xB4, '\u{017D}'),
    (0xB8, '\u{017E}'),
    (0xBC, '\u{0152}'),
    (0xBD, '\u{0153}'),
    (0xBE, '\u{0178}'),
];

/// Decode with the codec, replacing undecodable bytes: v1 passes `errors="replace"` on the
/// text path, probed with `Content-Transfer-Encoding: 8bit` and no `charset` —
/// `Caf\xe9` becomes `Caf\u{FFFD}`.
fn decode_with(codec: Codec, bytes: &[u8]) -> String {
    match codec {
        Codec::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Codec::Ascii => bytes
            .iter()
            .map(|byte| char::from(*byte).to_string())
            .collect::<String>()
            .chars()
            .map(|ch| if ch.is_ascii() { ch } else { '\u{FFFD}' })
            .collect(),
        Codec::Latin1 => bytes.iter().map(|byte| char::from(*byte)).collect(),
        Codec::Cp1252 => bytes
            .iter()
            .map(|byte| {
                if *byte < 0x80 {
                    char::from(*byte)
                } else if *byte < 0xa0 {
                    CP1252_C1[usize::from(*byte - 0x80)]
                } else {
                    // `0xA0..=0xFF` are the latin-1 characters: cp1252 only fills the
                    // `0x80..=0x9F` hole (probed: `caf\x92` → `caf\u{2019}`, `caf\xec` → `caf`).
                    char::from(*byte)
                }
            })
            .collect(),
        Codec::Latin15 => bytes
            .iter()
            .map(|byte| {
                LATIN15_C1
                    .iter()
                    .find(|(from, _)| *from == *byte)
                    .map_or(char::from(*byte), |(_, to)| *to)
            })
            .collect(),
        Codec::Utf16 => utf16_decode(bytes, None, true).0,
        Codec::Utf16Le => utf16_decode(bytes, Some(false), true).0,
        Codec::Utf16Be => utf16_decode(bytes, Some(true), true).0,
    }
}

/// Python's `utf-16` family. A `FF FE` / `FE FF` opening selects the order and is consumed; an
/// opening that starts with `FF` or `FE` but is not a BOM is an error, which is what leaves
/// `=?utf-16?b?/wBhAGE?=` literal. With no BOM CPython uses the interpreter's native order —
/// every machine Chalie runs on is little-endian, so that is what [`Codec::Utf16`] assumes.
/// `lossy` decides what an invalid unit becomes: `U+FFFD` in a body, because `get_content()`
/// decodes with `errors="replace"` (probed: a body whose bytes are `caf\xc3` comes back as
/// `caf\u{FFFD}`), or a failure in an encoded word, where CPython's
/// `email._encoded_words.decode` catches the `UnicodeDecodeError` and leaves the whole word
/// literal (probed: `=?utf-16le?b?YQBi?=` → that string unchanged, and `=?utf-16?b?YQBi?=`
/// too, while `=?utf-16?b?KgA3AD8A?=` decodes to `*7?`).
fn utf16_decode(bytes: &[u8], order: Option<bool>, lossy: bool) -> (String, bool) {
    let mut big_endian = order.unwrap_or(false);
    let mut at = 0;
    if bytes.starts_with(&[0xFF, 0xFE]) {
        big_endian = false;
        at = 2;
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        big_endian = true;
        at = 2;
    } else if matches!(bytes.first(), Some(0xFF) | Some(0xFE)) {
        return (String::new(), false);
    }
    let unit_at = |at: usize| -> Option<u16> {
        let pair = bytes.get(at..at + 2)?;
        Some(if big_endian {
            u16::from_be_bytes([pair[0], pair[1]])
        } else {
            u16::from_le_bytes([pair[0], pair[1]])
        })
    };
    let mut out = String::new();
    while at < bytes.len() {
        let Some(unit) = unit_at(at) else {
            // A trailing odd byte: Python replaces the incomplete unit.
            if !lossy {
                return (out, false);
            }
            out.push('\u{FFFD}');
            break;
        };
        at += 2;
        let ch = match unit {
            0xD800..=0xDBFF => {
                let low = unit_at(at);
                if matches!(low, Some(low) if (0xDC00..=0xDFFF).contains(&low)) {
                    let low = low.expect("a low surrogate");
                    at += 2;
                    let scalar =
                        0x1_0000 + (u32::from(unit - 0xD800) << 10) + u32::from(low - 0xDC00);
                    char::from_u32(scalar)
                } else {
                    None
                }
            }
            0xDC00..=0xDFFF => None,
            other => char::from_u32(u32::from(other)),
        };
        match ch {
            Some(ch) => out.push(ch),
            None if lossy => out.push('\u{FFFD}'),
            None => return (out, false),
        }
    }
    (out, true)
}

/// `decode_with` under the stricter rule an encoded word is held to: a charset CPython does not
/// know is decoded as utf-8 (`=?nope?q?caf=C3=A9?=` → `café`, probed), a charset it does know is
/// used for real, and a decode that fails leaves the word untouched.
fn decode_for_word(codec: Codec, bytes: &[u8]) -> Option<String> {
    let order = match codec {
        Codec::Utf16 => None,
        Codec::Utf16Le => Some(false),
        Codec::Utf16Be => Some(true),
        _ => return Some(decode_with(codec, bytes)),
    };
    let (text, ok) = utf16_decode(bytes, order, false);
    ok.then_some(text)
}

/// `binascii.a2b_base64(s, strict_mode=False)`, which is what `get_payload(decode=True)` and
/// a `base64` encoded-word both go through. Probed, it: ignores characters outside the
/// alphabet (`a!GVsbG8=` → `hello`), accepts missing padding (`aGVsbG8` → `hello`), stops at
/// the first pad (`YQ==YQ==` → `a`), and throws away the leftover bits (`YR` → `a`). It
/// fails — `binascii.Error` — when the digit count is one more than a multiple of four,
/// which is why `not base64!!` comes back undecoded (`imap_handler.py:176-177`).
fn base64_lenient(text: &[u8]) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out: Vec<u8> = Vec::new();
    let mut bits: u32 = 0;
    let mut held: u32 = 0;
    let mut digits: usize = 0;
    for &byte in text {
        if byte == b'=' {
            break;
        }
        let Some(value) = ALPHABET.iter().position(|&ch| ch == byte) else {
            continue;
        };
        digits += 1;
        // The value is an index into a 64-entry alphabet, so it always fits.
        bits = (bits << 6) | u32::try_from(value).expect("an alphabet index fits u32");
        held += 6;
        if held >= 8 {
            out.push((bits >> (held - 8)) as u8);
            held -= 8;
            bits &= (1 << held) - 1;
        }
    }
    if digits % 4 == 1 {
        return None;
    }
    Some(out)
}

/// `email.message.Message.get_payload(decode=True)` for a `base64` part: the line breaks go
/// first (`b''.join(payload.splitlines())`, `email/message.py:317`) and then
/// `email._encoded_words.decode_b` (`email/_encoded_words.py:100`) tries a padded strict
/// decode, a lenient decode, and a lenient padded decode — and when the count of alphabet
/// characters is 1 mod 4 all three fail, so it hands back **the payload itself, undecoded**.
/// Probed: `not base64!!` → `b'not base64!!'`, `!!!!` → `b''`, `SGVsbG8= ` → `b'Hello'`. The
/// three attempts produce the same bytes as [`base64_lenient`] when any of them succeeds, so
/// the length rule is the only branch that changes the answer.
fn base64_payload(body: &[u8]) -> Vec<u8> {
    let joined: Vec<u8> = body
        .iter()
        .copied()
        .filter(|byte| !matches!(byte, b'\r' | b'\n'))
        .collect();
    let alphabet = joined
        .iter()
        .filter(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
        .count();
    if alphabet % 4 == 1 {
        return joined;
    }
    base64_lenient(&joined).unwrap_or(joined)
}

/// `quoprimime.body_decode`, the `quoted-printable` payload decoder. Probed:
/// `abc=20def\r\nghi=\r\njkl` → `abc def\r\nghijkl` (the `=` at end of line takes the
/// terminator with it), `abc =  \r\ndef` → unchanged (a soft break must sit at the line end),
/// `=zz` and a truncated `=2` stay literal, `=C3=A9` → the two bytes, `a=3Db` → `a=b`.
fn qp_body_decode(text: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'=' {
            if let Some(terminator) = line_terminator_at(text, i + 1) {
                // A soft line break: the `=` and the newline both go.
                i += 1 + terminator;
                continue;
            }
            if i + 2 < text.len()
                && let (Some(hi), Some(lo)) = (hex(text[i + 1]), hex(text[i + 2]))
            {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
            out.push(b'=');
            i += 1;
            continue;
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// RFC 2047 §4.2 `encoded-word` `Q` encoding, the `=?...?q?...?=` variant of the same
/// decoder: `_` is a space, `=XX` is a byte, anything else is itself. Probed:
/// `=?utf-8?q?a=20b?=` → `a b`, `=?utf-8?q?a b?=` → `a b` (a literal space survives),
/// `=?utf-8?q?foo_=92_bar?=` → `foo \u{FFFD} bar` (0x92 is not valid utf-8).
fn qp_header_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'_' {
            out.push(b' ');
            i += 1;
            continue;
        }
        if bytes[i] == b'='
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The length of the CRLF, LF or CR terminator that starts at `at`, or `None` when the
/// line runs to the end of the input. lines.rs normalises the three terminators when it
/// unfolds (lines.rs:281); the byte-level walk below has to see which one it is so the
/// body offsets stay in bytes.
fn line_terminator_at(text: &[u8], at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    if rest.starts_with(b"\r\n") {
        Some(2)
    } else if matches!(rest.first(), Some(b'\n' | b'\r')) {
        Some(1)
    } else {
        None
    }
}

/// The bytes of the line starting at `at` without its terminator, and the position of the
/// next line.
fn line_at(text: &[u8], at: usize) -> (&[u8], usize) {
    match (at..text.len()).find_map(|i| line_terminator_at(text, i).map(|len| (i, len))) {
        Some((end, len)) => (&text[at..end], end + len),
        None => (&text[at..], text.len()),
    }
}

/// The RFC 2047 encoded words inside one header value, decoded the way `policy.default`
/// decodes them (probe a), including the rule that whitespace between two adjacent encoded
/// words is not significant.
fn decode_encoded_words(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut pending_ws = String::new();
    let mut after_word = false;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            pending_ws.push(chars[i]);
            i += 1;
            continue;
        }
        if let Some((decoded, next)) = encoded_word_at(&chars, i) {
            if !after_word {
                out.push_str(&pending_ws);
            }
            pending_ws.clear();
            out.push_str(&decoded);
            after_word = true;
            i = next;
            continue;
        }
        out.push_str(&pending_ws);
        pending_ws.clear();
        out.push(chars[i]);
        after_word = false;
        i += 1;
    }
    out.push_str(&pending_ws);
    out
}

/// One `=?charset?enc?text?=` at `at`, returning the decoded text and the index just past
/// it. `None` when the run is not an encoded word, in which case the caller emits the
/// leading `=` as text and tries again one character along — which is how
/// `==?utf-8?q?a?=` → `=a` and `=?utf-8?q?a?b?=` → literal both fall out.
fn encoded_word_at(chars: &[char], at: usize) -> Option<(String, usize)> {
    if chars.get(at) != Some(&'=') || chars.get(at + 1) != Some(&'?') {
        return None;
    }
    let mut i = at + 2;
    let mut charset = String::new();
    while let Some(&ch) = chars.get(i) {
        if ch == '?' {
            break;
        }
        if ch.is_whitespace() || !is_token_char(ch) {
            return None;
        }
        charset.push(ch);
        i += 1;
    }
    if chars.get(i) != Some(&'?') {
        return None;
    }
    i += 1;
    let encoding = *chars.get(i)?;
    if !matches!(encoding, 'q' | 'Q' | 'b' | 'B') {
        return None;
    }
    i += 1;
    if chars.get(i) != Some(&'?') {
        return None;
    }
    i += 1;
    let start = i;
    while chars.get(i).is_some_and(|&ch| ch != '?') {
        i += 1;
    }
    if chars.get(i) != Some(&'?') || chars.get(i + 1) != Some(&'=') {
        return None;
    }
    let text: String = chars[start..i].iter().collect();
    // A base64 payload may not *start* with padding: `=?utf-8?B?=x?=` stays literal.
    if matches!(encoding, 'b' | 'B') && text.starts_with('=') {
        return None;
    }
    let bytes = if matches!(encoding, 'q' | 'Q') {
        qp_header_decode(&text)
    } else {
        // A base64 word that is not decodable at all (one digit past a multiple of four) makes
        // CPython leave the word literal rather than empty: the `None` this returns is what
        // `email._encoded_words.decode` reads as `_SyntaxError`.
        base64_lenient(text.as_bytes())?
    };
    let codec = codec_for(&charset).unwrap_or(Codec::Utf8);
    Some((decode_for_word(codec, &bytes)?, i + 2))
}

/// The RFC 2047 `atom` alphabet a charset may be written in (`*` is excluded: CPython's
/// encoded-word regex refuses it so that `=?*?=`-shaped noise stays literal).
fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(
            ch,
            '!' | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '+'
                | '-'
                | '/'
                | '='
                | '^'
                | '`'
                | '{'
                | '|'
                | '}'
                | '~'
        )
}

// -- content types and MIME parameters ---------------------------------------------------

/// v1 `part.get_content_type()` (`imap_handler.py:200`, `:214`, `:224`) — the major/minor
/// pair lower-cased. A part with no Content-Type at all answers `text/plain`, which is what
/// CPython's parser gives an unnamed segment too (probe: a blank segment between two
/// boundary lines walks as `text/plain` with an empty payload).
fn content_type_of(headers: &[Header]) -> String {
    match header_value(headers, "content-type") {
        Some(value) if !value.is_empty() => value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase(),
        _ => "text/plain".to_string(),
    }
}

/// v1 `part.get_content_maintype()` — the token before the `/` of the content type.
fn maintype_of(content_type: &str) -> &str {
    content_type.split('/').next().unwrap_or(content_type)
}

/// v1 `part.get_content_subtype()`.
fn subtype_of(content_type: &str) -> &str {
    content_type.rsplit('/').next().unwrap_or(content_type)
}

/// The `content_disposition` of the Content-Disposition header, which is what
/// `EmailMessage.is_attachment()` compares (`email/message.py:536`, via the header object in
/// `email/headerregistry.py`): the value up to the first `;`, RFC 822 comments included,
/// whitespace trimmed, lower-cased. Probed, `Content-Disposition` → `is_attachment()`:
/// `Attachment` → true, `attachment; filename=x` → true, `inline` → false,
/// `ATTACHMENT(x)` → **true** (the header object drops the comment `(x)`, while
/// `Message.get_content_disposition()` would report `attachment(x)` — v1 never calls that
/// one, so only the header-object reading is ported), `attachment (note); filename=z` → true.
fn content_disposition_of(headers: &[Header]) -> Option<String> {
    let value = header_value(headers, "content-disposition")?;
    // Probe i: the comment is part of what `get_content_disposition()` hands back —
    // `Content-Disposition: ATTACHMENT(x)` reads as `attachment(x)`, and `attachment(x);
    // filename=y.pdf` as `attachment(x)` — so this is the value up to the first `;`, trimmed and
    // lower-cased, comments included.
    Some(
        value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase(),
    )
}

/// One parameter of a header value: names are case-insensitive, quoted strings are respected so
/// `name="a;b.txt"` is one value (probe n), and both RFC 2231 shapes are decoded — the single
/// `name*=UTF-8''caf%C3%A9.pdf` and the split `name*0*=` / `name*1*=` series — as
/// `Message.get_param` answers it under `policy=email.policy.default` (`email/message.py:1090`,
/// `email/_header_value_parser.py`). Two rules shape every answer: `get_param` takes the **first**
/// match, so the wire order decides, and a continuation series counts as one entry sitting where
/// its first chunk is. The full set of probed rules is in probe n. A present-but-empty value is
/// still a value: `filename=""` answers `""` and therefore stops the Content-Type `name` fallback
/// (probe p).
fn param_value(headers: &[Header], header: &str, name: &str) -> Option<String> {
    let value = header_value(headers, header)?;
    let wanted = name.to_ascii_lowercase();
    // Pass 1: name every parameter the way `_parseparam` plus `decode_params` do it — split at
    // the first `=`, lowercase the name, trim both sides, then un-quote the value — and mark the
    // continuation chunks of the wanted parameter. The
    // chunk grammar is `email/utils.py`'s `rfc2231_continuation`, `^(\w+)\*(([0-9]+)\*?)?$`:
    // parameter name, `*`, digits, and an optional trailing `*` that says the value is
    // percent-encoded. Anything that does not fit that grammar is an ordinary parameter, so
    // `filename*+1*=` and `filename*1x*=` are invisible to a lookup of `filename`.
    let mut entries: Vec<Param> = Vec::new();
    for param in split_parameters(value) {
        let (raw_name, raw_value) = match param.split_once('=') {
            Some((name, value)) => (name.trim().to_ascii_lowercase(), value.trim().to_string()),
            None => (param.trim().to_ascii_lowercase(), String::new()),
        };
        let extended = raw_name.ends_with('*');
        let stem = raw_name.strip_suffix('*').unwrap_or(&raw_name);
        // The parameter a name refers to is the name without its RFC 2231 markers: the trailing
        // `*` and, for a chunk, the digits before it. `filename*1x*` and `filename*+1*` keep the
        // junk in the middle, so they name something else and are ignored here.
        let base = continuation_chunk(stem).map_or_else(|| stem.to_string(), |(base, _)| base);
        let chunk = continuation_chunk(stem).filter(|(candidate, _)| *candidate == wanted);
        entries.push(match chunk {
            Some((_, index)) => Param {
                name: base,
                series: true,
                extended,
                index,
                value: unquote(&raw_value),
            },
            None => Param {
                name: base,
                series: false,
                extended,
                index: String::new(),
                value: unquote(&raw_value),
            },
        });
    }
    // Pass 2: first entry wins, and a series answers as a whole at its first chunk.
    for (position, entry) in entries.iter().enumerate() {
        if entry.name != wanted {
            continue;
        }
        if entry.series {
            if entries[..position]
                .iter()
                .any(|earlier| earlier.series && earlier.name == wanted)
            {
                continue; // a later chunk of a series that has already been answered
            }
            return Some(collapse_chunks(&entries, &wanted));
        }
        if entry.extended {
            if let Some(decoded) = rfc2231_value(&entry.value) {
                return Some(decoded);
            }
            // A single-form RFC 2231 value the parser throws away whole leaves no parameter
            // behind, so the search continues with whatever follows it.
            continue;
        }
        return Some(entry.value.clone());
    }
    None
}

/// One parameter of a header, as `_parseparam` and `decode_params` see it
/// (`email/message.py:1041`, `email/utils.py`). No kind tag: `series` says whether this entry is
/// an RFC 2231 continuation chunk, `extended` whether its name carried the trailing `*` that
/// makes its value percent-encoded.
struct Param {
    /// The parameter name, lowercased by `_parseparam`. For a chunk this is the parameter the
    /// chunk belongs to, not the chunk name.
    name: String,
    series: bool,
    extended: bool,
    /// The chunk number as canonical decimal text — leading zeros stripped, all zeros left as
    /// `0`. CPython's `int()` is unbounded and the number is only ever *ordered*, so a 20-digit
    /// index (`filename*99999999999999999999*=A`) has to work; text compares exactly.
    index: String,
    value: String,
}

/// The parameter name and chunk number of a continuation name such as `filename*0` — the part of
/// `rfc2231_continuation` that is left once the trailing `*` has been taken off. Digits only, or
/// it is not a chunk.
fn continuation_chunk(stem: &str) -> Option<(String, String)> {
    let (base, digits) = stem.rsplit_once('*')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let canonical = digits.trim_start_matches('0');
    Some((
        base.to_string(),
        if canonical.is_empty() {
            "0".to_string()
        } else {
            canonical.to_string()
        },
    ))
}

/// The continuation form of an RFC 2231 parameter, reassembled the way the default policy's
/// header parser does it: chunks in index order, the `charset''value` prefix read off chunk 0
/// only, every other chunk percent-decoded, and the bytes joined **before** they are decoded — so
/// a `%` escape cut in half at a chunk boundary is not stitched back together
/// (`filename*0*=UTF-8''caf%C3; filename*1*=A9.pdf` → `caf\u{FFFD}A9.pdf`, probe n). A chunk that
/// is not extended contributes its un-quoted text and no charset is expected from it, which is
/// why `filename*0=B; filename*1=C` answers `BC` while `filename*0*=B; filename*1*=C` answers
/// `C`.
fn collapse_chunks(entries: &[Param], wanted: &str) -> String {
    let mut chunks: Vec<&Param> = entries
        .iter()
        .filter(|entry| entry.series && entry.name == wanted)
        .collect();
    // Stable sort on (length, digits) is numeric order for non-negative decimal text, and a
    // repeated index keeps its wire order (`…filename*0*=A; filename*0*=Z; filename*1*=B` → `AZB`).
    chunks.sort_by_key(|chunk| (chunk.index.len(), chunk.index.as_str()));
    let mut charset = String::new();
    let mut bytes: Vec<u8> = Vec::new();
    for chunk in chunks {
        if !chunk.extended {
            bytes.extend(chunk.value.as_bytes());
        } else if chunk.index != "0" {
            bytes.extend(percent_decode(&chunk.value));
        } else if let Some((declared, rest)) = rfc2231_prefix(&chunk.value) {
            charset = declared.to_string();
            bytes.extend(percent_decode(rest));
        }
        // A chunk 0 that spells no `charset''value` contributes nothing at all, not even its own
        // text (probe n).
    }
    match codec_for(&charset) {
        Some(codec) => decode_with(codec, &bytes),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// The parameter runs of a header value, split on `;` outside quoted strings, with quoted
/// strings and their escapes kept whole.
fn split_parameters(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0_usize;
    for ch in value.chars().skip_while(|c| c.is_whitespace()) {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            // RFC 822 comments are not parameters: `attachment; x=1 (a; b)` has one `x` (probed
            // through `get_params`, which drops the comment the same way).
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth = depth.saturating_sub(1),
            ';' if !quoted && depth == 0 => {
                out.push(current.trim().to_string());
                current = String::new();
            }
            _ if depth == 0 => current.push(ch),
            _ => {}
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

/// The single-form RFC 2231 parameter (`name*=UTF-8''caf%C3%A9.pdf`), as
/// `email.utils.collapse_rfc2231_value` reads it: the bytes are percent-decoded and then decoded
/// with the declared charset, and a charset with no codec here is read as utf-8 with replacement
/// (`xyz-9''caf%E9.pdf` → `caf\u{FFFD}.pdf`, `xyz-9''caf%C3%A9.pdf` → `café.pdf`, probe n). A
/// value with no `'` in it at all is literal text (`filename*=B.pdf` → `B.pdf`); one that has a
/// `'` but spells no valid `charset''value` is dropped **whole** by the header parser —
/// `filename*=UTF-8'B` and `filename*=*UTF-8''B.pdf` both leave `attachment;` behind and
/// `get_filename()` answers `None` — which is why this returns [`None`] and the caller keeps
/// looking.
fn rfc2231_value(raw: &str) -> Option<String> {
    if !raw.contains('\'') {
        return Some(unquote(raw));
    }
    let (charset, value) = rfc2231_prefix(raw)?;
    let bytes = percent_decode(value);
    Some(match codec_for(charset) {
        Some(codec) => decode_with(codec, &bytes),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// The `charset''percent-encoded` shape, splitting off the charset and leaving the value. The
/// charset may be empty (`''x` is accepted, probe n) but may hold nothing outside the RFC 2231
/// attrchar set: `%20''`, `9''`, `a_b''`, `a~b''` and `iso-8859-1''` are read, `*UTF-8''`,
/// `a b''` and `a*b''` are not, and a language tag (`UTF-8'en''B`) kills the whole chunk.
fn rfc2231_prefix(raw: &str) -> Option<(&str, &str)> {
    let (charset, value) = raw.split_once("''")?;
    if !charset.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'!' | b'#' | b'$' | b'%' | b'&' | b'+' | b'-' | b'.' | b'_' | b'~'
            )
    }) {
        return None;
    }
    Some((charset, value))
}

fn percent_decode(raw: &str) -> Vec<u8> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// A MIME quoted-string, with the backslash escapes Python's parser drops.
fn unquote(value: &str) -> String {
    let value = value.trim();
    let inner = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    out
}

/// The first value of a header, case-insensitively — v1 `msg.get(name)` (`imap_handler.py:91`).
fn header_value<'h>(headers: &'h [Header], name: &str) -> Option<&'h str> {
    let wanted = name.to_ascii_lowercase();
    headers
        .iter()
        .find(|header| header.name == wanted)
        .map(|header| header.value.as_str())
}

// -- the part tree, read off the wire ----------------------------------------------------

/// One header line of one entity: the name lower-cased (v1 reads every header through
/// `msg.get(name)`, which is case-insensitive, `imap_handler.py:91`) and the value with its
/// folded continuation already joined by [`unfold_field_lines`] and its encoded-words decoded by
/// [`decode_encoded_words`] — the `policy.default` reading of probe a.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// A MIME entity read from its own wire bytes: `raw` is the whole entity, `body_start` is
/// where its body begins inside `raw`, and `parts` holds the entities it contains — the
/// children of a `multipart/*` (split on its boundary line) or the single message inside a
/// `message/rfc822`. Keeping the wire bytes per entity is what lets a body be read from the
/// entity that owns it, exactly as v1's `msg.walk()` hands back part objects
/// (`imap_handler.py:183`, `:211`).
#[derive(Clone, Debug)]
pub struct Part<'a> {
    pub headers: Vec<Header>,
    pub body_start: usize,
    pub raw: &'a [u8],
    pub parts: Vec<Part<'a>>,
}

impl<'a> Part<'a> {
    /// Read one entity off its wire bytes: the header block, where its body starts, and the
    /// entities it contains. This is `email.message_from_bytes(header_bytes,
    /// policy=email.policy.default)` (`imap_handler.py:105`) — a whole message and one
    /// `multipart` entity are read by the same code, and nothing here raises: CPython's parser
    /// accepts whatever arrives and records what it did not like as a defect.
    pub fn from_wire(raw: &'a [u8]) -> Part<'a> {
        let (headers, body_start) = read_entity(raw);
        let content_type = content_type_of(&headers);
        let children = if maintype_of(&content_type) == "multipart" {
            match param_value(&headers, "content-type", "boundary") {
                Some(boundary) if !boundary.is_empty() => {
                    split_boundary(raw, body_start, &boundary)
                }
                _ => Vec::new(),
            }
        } else if maintype_of(&content_type) == "message" && subtype_of(&content_type) == "rfc822" {
            // `message/rfc822` is a container for CPython: `get_payload()` answers a list with
            // one message in it and `get_payload(decode=True)` answers None (probe p23), so the
            // body region becomes a child entity of its own.
            vec![Part::from_wire(&raw[body_start.min(raw.len())..])]
        } else {
            Vec::new()
        };
        Part {
            headers,
            body_start,
            raw,
            parts: children,
        }
    }

    /// v1 `part.get_filename()` (`email/message.py:566`): the `filename` parameter of
    /// Content-Disposition, else the `name` parameter of Content-Type — and nothing else, so
    /// a `filename` on Content-Type or a `name` on Content-Disposition is *not* a filename
    /// (probed: Content-Type `filename=ctf.pdf` with Content-Disposition `name=cdn` answers
    /// `None`). The result is stripped, as Python strips it.
    pub fn filename(&self) -> Option<String> {
        let found = param_value(&self.headers, "content-disposition", "filename")
            .or_else(|| param_value(&self.headers, "content-type", "name"))?;
        let found = found.trim();
        (!found.is_empty()).then(|| found.to_string())
    }

    pub fn content_type(&self) -> String {
        content_type_of(&self.headers)
    }

    pub fn maintype(&self) -> String {
        maintype_of(&self.content_type()).to_string()
    }

    pub fn is_multipart(&self) -> bool {
        self.maintype() == "multipart"
    }

    /// v1 `part.is_attachment()` — the Content-Disposition reading above
    /// (`email/message.py:536`).
    pub fn is_attachment_header(&self) -> bool {
        // Probe i again: `is_attachment()` answers True for `attachment(x)` as well as plain
        // `attachment`, so the test is on the disposition *word* — the value cut at the first
        // `(` or whitespace — and not on the whole string.
        content_disposition_of(&self.headers).is_some_and(|value| {
            value
                .split(|ch: char| ch == '(' || ch.is_whitespace())
                .next()
                == Some("attachment")
        })
    }

    /// v1 `_is_attachment` (`imap_handler.py:136`): `is_attachment()` **or** a filename with a
    /// non-multipart maintype. Probed consequence: `Content-Type: text/plain; name="note.txt"`
    /// with no Content-Disposition is not `is_attachment()` but *is* `_is_attachment`, so it is
    /// dropped from the body and picked up as an attachment.
    pub fn is_attachment(&self) -> bool {
        self.is_attachment_header() || (self.filename().is_some() && !self.is_multipart())
    }

    /// The body bytes, with the Content-Transfer-Encoding undone — v1
    /// `part.get_payload(decode=True)` (`imap_handler.py:175`). Transfer decoding stops at a
    /// container: a `multipart/*` answers `None`, and `message/rfc822` is handled by
    /// [`Part::payload_bytes`] before it gets here.
    pub fn payload(&self) -> Option<Vec<u8>> {
        if self.is_multipart() || self.maintype() == "message" {
            return None;
        }
        let body = self.raw_body();
        match header_value(&self.headers, "content-transfer-encoding")
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("base64") => Some(base64_payload(body)),
            Some("quoted-printable") => Some(qp_body_decode(body)),
            _ => Some(body.to_vec()),
        }
    }

    /// The body bytes with no transfer decoding — Python's `get_payload(decode=False)`, which
    /// for a `multipart/*` answers the joined children and for `message/rfc822` answers the
    /// inner message's text.
    pub fn raw_body(&self) -> &[u8] {
        &self.raw[self.body_start.min(self.raw.len())..]
    }

    /// v1 `_part_payload_bytes` (`imap_handler.py:170`): the decoded payload of an attachment,
    /// and for a `message` part the inner message written whole, because
    /// `get_payload(decode=True)` answers `None` there. `as_bytes()` re-serialises; the wire
    /// bytes of the inner entity are what was parsed, so they are handed back.
    pub fn payload_bytes(&self) -> Vec<u8> {
        if self.maintype() == "message" {
            return match self.parts.first() {
                Some(inner) => inner.raw.to_vec(),
                None => Vec::new(),
            };
        }
        self.payload().unwrap_or_default()
    }

    /// v1 `part.get_content()` for a text part (`imap_handler.py:199`): the payload decoded
    /// with the part's own charset, **`us-ascii` when it names none** — `get_text_content` uses
    /// `msg.get_charset() or DEFAULT_CHARSET` (`email/contentmanager.py`), and `DEFAULT_CHARSET`
    /// is `us-ascii`, so a `text/plain` part with no `charset=` and a base64 body of
    /// `c3 a9` decodes to `caf\u{FFFD}\u{FFFD}`, not to `café` (probe o). A charset Python has
    /// no codec for raises there — probed `charset=x-nope`, `charset=unknown-8bit` and
    /// `charset=""`, all `LookupError: unknown encoding: …`, which is
    /// [`MailError::UnknownCharset`] here.
    /// Divergence, recorded: `get_content()` also un-flows a `format=flowed` body
    /// (`email/contentmanager.py`), which nothing in this lane's fixtures uses.
    pub fn text(&self) -> Result<String, MailError> {
        let bytes = self.payload().unwrap_or_default();
        let charset = param_value(&self.headers, "content-type", "charset")
            .unwrap_or_else(|| "us-ascii".to_string());
        match codec_for(&charset) {
            Some(codec) => Ok(decode_with(codec, &bytes)),
            None => Err(MailError::UnknownCharset(charset)),
        }
    }
}

/// v1 `msg.walk()` (`imap_handler.py:182`, `:210`) — pre-order over the entity tree.
pub fn walk_parts<'a>(part: &'a Part<'a>) -> Vec<&'a Part<'a>> {
    let mut out = vec![part];
    for child in &part.parts {
        out.extend(walk_parts(child));
    }
    out
}

/// The header block of one entity: every header line up to the blank line that ends it, and
/// the position where the body starts.
///
/// The scan runs on raw bytes because the two decisions lines.rs does not make have to be
/// made on the wire: a blank line ends the block, and a line that is neither a `name:` header
/// nor a continuation *is* the body (probed: `Subject: a\nbody` parses with Subject `a` and
/// body `body`). The continuation lines inside the block are then joined by
/// [`unfold_field_lines`], which is the folding of probe a — a header split over
/// `Subject: one\r\n  two` arrives as one value `one  two`.
fn read_entity(raw: &[u8]) -> (Vec<Header>, usize) {
    let mut at = 0;
    let mut headers_end = 0;
    let mut saw_header = false;
    while at < raw.len() {
        let (line, next) = line_at(raw, at);
        if line.is_empty() {
            return (parse_header_block(&raw[..headers_end]), next);
        }
        if matches!(line.first(), Some(b' ' | b'\t')) {
            if !saw_header {
                // Whitespace with no header line to fold on to: the body starts here.
                return (parse_header_block(&raw[..headers_end]), at);
            }
            headers_end = next;
            at = next;
            continue;
        }
        if !is_header_line(line) {
            return (parse_header_block(&raw[..headers_end]), at);
        }
        saw_header = true;
        headers_end = next;
        at = next;
    }
    (parse_header_block(&raw[..headers_end]), raw.len())
}

/// A `name:` line — the name is RFC 5322 `ftext` up to the first colon. Anything else is
/// content, which is how CPython ends a header block that has no blank line in it.
fn is_header_line(line: &[u8]) -> bool {
    let Some(colon) = line.iter().position(|byte| *byte == b':') else {
        return false;
    };
    colon > 0 && line[..colon].iter().all(is_header_byte)
}

/// RFC 5322 `ftext`: printable US-ASCII except the colon itself.
fn is_header_byte(byte: &u8) -> bool {
    (33..=126).contains(byte) && *byte != b':'
}

/// RFC 5322 §2.2.3 unfolding of a whole header block: a physical line opening with whitespace
/// continues the line before it, the line break between them is removed and the opening
/// whitespace is kept as content.
///
/// This is deliberately not the package's own [`super::lines::unfold`] (lines.rs:280), which
/// implements the vCard and iCalendar folding rule where that whitespace is *not* content and is
/// dropped. Probe a, third row: `policy.default` reads
/// `Subject: =?utf-8?Q?caf=C3=A9?=\r\n =20morning` as `café =20morning` — the space survives, and
/// without it the two halves fuse into one malformed encoded-word (`=?utf-8?Q?caf=C3=A9 =20morning?=`
/// is not a word at all) and the subject arrives mangled. Same for
/// `X-Long: one\r\n  two` → `one  two` and `Subject: a\r\n\t\tb` → `a\t\tb`.
fn unfold_field_lines(block: &str) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    for line in block.split(['\n', '\r']) {
        if line.is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t'])
            && let Some(previous) = fields.last_mut()
        {
            previous.push_str(line);
            continue;
        }
        fields.push(line.to_string());
    }
    fields
}

/// Read the header block into name/value pairs: unfolded by [`unfold_field_lines`], split at the
/// first colon, and each value run through [`decode_encoded_words`] so what arrives here is what
/// `policy.default` hands v1 (`imap_handler.py:106`). Divergence, recorded: CPython keeps a
/// header byte that is not ASCII as a lone surrogate (RFC 6532 style, probed: raw UTF-8
/// `Subject: café` round-trips byte for byte), Rust replaces it with U+FFFD — the same text
/// for any real message, a different character for a corrupt one.
fn parse_header_block(block: &[u8]) -> Vec<Header> {
    let text = String::from_utf8_lossy(block).into_owned();
    let mut headers = Vec::new();
    for line in unfold_field_lines(&text) {
        if line.trim().is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        // RFC 5322 §3.6.8: the whitespace between the colon and the value is not part of it, but
        // whitespace anywhere else is — `Subject: x  ` reads back as `x  `, and a folded
        // `Subject: a\r\n\t\tb` as `a\t\tb` (both probed against `policy.default`).
        let value = value.trim_start_matches(char::is_whitespace);
        headers.push(Header {
            name: name.trim().to_ascii_lowercase(),
            value: decode_encoded_words(value),
        });
    }
    headers
}

/// The children of a `multipart/*`, cut on its boundary lines. The line break in front of a
/// boundary line belongs to the delimiter, not to the part before it — probed: a `text/plain`
/// child of a `multipart/alternative` answers payload `b'plain body'`, no trailing newline,
/// while the body of a single-part message keeps its own (`b'hi\\r\\n'`).
fn split_boundary<'a>(raw: &'a [u8], from: usize, boundary: &str) -> Vec<Part<'a>> {
    let marker = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut segment_start: Option<usize> = None;
    let mut at = from;
    while at < raw.len() {
        let (line, next) = line_at(raw, at);
        if line.starts_with(marker.as_bytes()) {
            let rest = &line[marker.len()..];
            if rest.starts_with(b"--") {
                close_segment(raw, &mut segment_start, at, &mut parts);
                return parts; // the epilogue after the closing line is not a part.
            }
            if rest.iter().all(|byte| byte.is_ascii_whitespace()) {
                close_segment(raw, &mut segment_start, at, &mut parts);
                segment_start = Some(next);
            }
        }
        at = next;
    }
    // No closing line: CPython still yields the part that was open.
    close_segment(raw, &mut segment_start, raw.len(), &mut parts);
    parts
}

fn close_segment<'a>(
    raw: &'a [u8],
    segment_start: &mut Option<usize>,
    boundary_line: usize,
    parts: &mut Vec<Part<'a>>,
) {
    let Some(start) = segment_start.take() else {
        return;
    };
    let mut end = boundary_line;
    if end > start {
        // Drop the one line break the delimiter took with it.
        for candidate in end.saturating_sub(2)..end {
            if line_terminator_at(raw, candidate) == Some(end - candidate) {
                end = candidate;
                break;
            }
        }
    }
    if end >= start {
        parts.push(Part::from_wire(&raw[start..end]));
    }
}

// -- the address and date fields ---------------------------------------------------------

/// v1 `email.utils.parseaddr(_hdr(msg, "From"))` (`imap_handler.py:107`) — the display name
/// and the address of a *single* address. Probed, case by case:
/// `Name <a@b.c>` → `("Name", "a@b.c")`; bare `a@b.c` → `("", "a@b.c")`;
/// `A <a@b.c>, B <c@d.e>` → `("", "")` because `parseaddr` gives up when the field holds more
/// than one address (`email/utils.py`: `if not addrs or len(addrs) > 1`);
/// `"Doe, J." <a@b.c>` → `("Doe, J.", "a@b.c")` but the unquoted `Doe, J. <a@b.c>` →
/// `("", "")` (the comma makes two); `a@b.c (Name)` → `("Name", "a@b.c")` — a comment *is* the
/// display name of a bare address, while `<a@b.c> (X)` → `("", "a@b.c")` keeps the comment to
/// itself; `x@y.z (a) (b)` → `("a b", "x@y.z")`; `plain text only` → `("", "plain")`;
/// `a@b.c;`, `a@b.c <>` and the unbalanced `a@b.c)` → `("", "")`; the group form
/// `From: a@b.c` → `("", "a@b.c")`.
/// Divergence, recorded: CPython runs the full RFC 5322 grammar (`domain-literal`, routes,
/// nested groups); this reads the shapes above, which is every shape the IMAP lane's fixtures
/// and real servers put in a `From`.
pub fn parse_addr(field: &str) -> (String, String) {
    let field = pre_validate(field);
    let Some(units) = split_address_units(&field) else {
        return (String::new(), String::new());
    };
    if units.len() != 1 {
        return (String::new(), String::new());
    }
    one_address(&units[0])
}

/// `_pre_parse_validation` (`email/_parseaddr.py`): an unbalanced quote, bracket, angle or
/// parenthesis — or a bare semicolon, which CPython reads as a route — blanks the whole field
/// before anything is parsed, so `a@b.c)` answers `("", "")`.
fn pre_validate(field: &str) -> String {
    let mut quotes = 0_usize;
    let mut pairs: [i64; 3] = [0, 0, 0]; // () <> []
    let mut escaped = false;
    for ch in field.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => quotes += 1,
            '(' => pairs[0] += 1,
            ')' => pairs[0] -= 1,
            '<' => pairs[1] += 1,
            '>' => pairs[1] -= 1,
            '[' => pairs[2] += 1,
            ']' => pairs[2] -= 1,
            _ => {}
        }
    }
    if !quotes.is_multiple_of(2) || pairs != [0, 0, 0] || field.contains(';') {
        return String::new();
    }
    field.to_string()
}

/// The address units of a field, split on the commas that sit outside every quote, comment
/// and angle; the group form `Name: a@b.c` drops its group name first. `None` means the field
/// is not an address list at all.
fn split_address_units(field: &str) -> Option<Vec<String>> {
    let trimmed = field.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut quoted = false;
    let mut comment = 0_usize;
    let mut angle = 0_usize;
    let mut split_at: Option<usize> = None;
    for (index, ch) in trimmed.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => comment += 1,
            ')' if !quoted => comment = comment.saturating_sub(1),
            '<' if !quoted => angle += 1,
            '>' if !quoted => angle = angle.saturating_sub(1),
            ':' if !quoted && comment == 0 && angle == 0 && split_at.is_none() => {
                split_at = Some(index)
            }
            _ => {}
        }
    }
    let body = match split_at {
        // A group: the name before the colon is not a display name (probed).
        Some(index) => trimmed[index + 1..].trim(),
        None => trimmed,
    };
    if body.is_empty() {
        return Some(Vec::new());
    }
    let mut units = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut comment = 0_usize;
    let mut angle = 0_usize;
    for ch in body.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            '(' if !quoted => {
                comment += 1;
                current.push(ch);
            }
            ')' if !quoted => {
                comment = comment.saturating_sub(1);
                current.push(ch);
            }
            '<' if !quoted => {
                angle += 1;
                current.push(ch);
            }
            '>' if !quoted => {
                angle = angle.saturating_sub(1);
                current.push(ch);
            }
            ',' if !quoted && comment == 0 && angle == 0 => {
                units.push(current.trim().to_string());
                current = String::new();
            }
            _ => current.push(ch),
        }
    }
    units.push(current.trim().to_string());
    units.retain(|unit| !unit.is_empty());
    Some(units)
}

/// One address unit: comments pulled out, then the angle-addr if there is one.
fn one_address(unit: &str) -> (String, String) {
    let (comments, rest) = take_comments(unit);
    let rest = rest.trim();
    if let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else {
            return (String::new(), String::new());
        };
        let spec = rest[start + 1..start + end].trim();
        if spec.is_empty() {
            return (String::new(), String::new());
        }
        let display = unquote(rest[..start].trim()).trim().to_string();
        return (display, spec.to_string());
    }
    let phrase: Vec<&str> = rest.split_whitespace().collect();
    let Some(first) = phrase.first() else {
        return (String::new(), String::new());
    };
    // A bare spec keeps its comment as the display name; a phrase with no `@` at all still
    // answers its first word as the address (`plain text only` → `("", "plain")`).
    let display = if rest.contains('@') {
        comments.join(" ")
    } else {
        String::new()
    };
    (display, unquote(first).trim().to_string())
}

/// The `(...)` comments of a unit, and the unit without them. Nested comments count, as they
/// do in RFC 5322.
fn take_comments(unit: &str) -> (Vec<String>, String) {
    let mut comments = Vec::new();
    let mut rest = String::with_capacity(unit.len());
    let mut depth = 0_usize;
    let mut current = String::new();
    let mut quoted = false;
    for ch in unit.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                if depth == 0 {
                    rest.push(ch);
                }
            }
            '(' if !quoted => {
                depth += 1;
            }
            ')' if !quoted && depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    comments.push(current.trim().to_string());
                    current = String::new();
                } else {
                    current.push(ch);
                }
            }
            _ if depth > 0 => current.push(ch),
            _ => rest.push(ch),
        }
    }
    (comments, rest)
}

/// v1 `_safe_date` (`imap_handler.py:96`): parse the `Date` header and write
/// `parsedate_to_datetime(s).isoformat()`; any failure at all is `""`.
pub fn safe_date(value: &str) -> String {
    parsedate_to_iso(value).unwrap_or_default()
}

/// The six components of a parsed date plus the zone, in seconds, `None` for a naive one —
/// the shape `_parsedate_tz` returns before `parsedate_to_datetime` turns it into a `datetime`.
struct When {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    offset: Option<i64>,
}

/// v1 `_safe_date` (`imap_handler.py:96`): the `Date` header as an ISO 8601 string, `""` when it
/// cannot be read. Probed: on 3.11 `parsedate_to_datetime` **raises** `ValueError: Invalid date
/// value or format "…"` for an unparseable header rather than answering `None`, and the
/// `datetime(…)` constructor itself raises for an out-of-range component — v1 catches both and
/// stores `""`, so every failure below is `None`.
///
/// The reading is ported field for field from `email/_parseaddr.py::_parsedate_tz`, because the
/// quirks there decide what v1 wrote into the store and a "clean" RFC 2822 parser would not
/// reproduce them. Probed consequences, all covered by tests:
///
/// * a zone is only a zone when it is in `_timezones` — `UT`, `UTC`, `GMT`, `Z` and the fourteen
///   US names — looked up case-insensitively (probed `GmT` → `+00:00`). Any other name, `CET`
///   and `CEST` included, is not a zone at all: the datetime stays **naive** and `isoformat()`
///   writes no offset;
/// * `-0000` is naive too — a UTC stamp that disclaims the source zone — while `+0000` is a real
///   `+00:00`;
/// * a numeric zone goes through `int()`, so it is hundreds of an hour: `+010` → `+00:10`,
///   `+0130` → `+01:30`; the colon form `+01:00` is not an int and not a name, so it is no zone;
/// * a numeric zone of `±2400` or more is a `ValueError` from `timezone(timedelta(…))` (`+9999`,
///   `+2400`, `-2400` all probed), which is `""` like everything else, but it is *not* a naive
///   datetime and is not treated as one here;
/// * the weekday is optional, may be glued to the day (`Mon,06 Jan …`), and a field after the
///   zone is thrown away (`… +0100 extra junk` still parses); the RFC 850 `06-Jan-25` form is
///   expanded, day and month may be swapped (`Jan 06 …`, `6 Jan …`), a two-part clock gets
///   `seconds = 00`, a dot-separated clock (`12.00.00`) is accepted, and a trailing comma on the
///   day, year or clock is dropped;
/// * a two-digit year is POSIX-folded with `> 68 → +1900`, else `+2000` — probed `69` → **1969**
///   and `68` → **2068**, which a symmetric "2000..2069" rule gets wrong;
/// * month names are exactly the 24 of `_monthnames`, so `Sept` fails and `September` works.
///
/// Divergence, recorded: Python's `int()` also accepts digit separators (`1_00`) and non-ASCII
/// decimal digits, and it has no range limit. Neither appears in a real `Date` header; the only
/// visible case is a numeric zone with more than 18 digits, which Python rejects as out of range
/// and Rust rejects as unparsable — `""` both ways.
fn parsedate_to_iso(value: &str) -> Option<String> {
    let when = parsedate_fields(value)?;
    // The checks `datetime(yy, mm, dd, thh, tmm, tss)` and `timezone(timedelta(seconds=…))`
    // make, which v1's `except` turns into `""`. Probed: hour `24`/`30`, minute `61`, second
    // `60`, `32 Jan`, `29 Feb 2023`, offset `+9999`.
    if !(1..=999_999_999).contains(&when.year)
        || when.hour < 0
        || when.hour > 23
        || when.minute < 0
        || when.minute > 59
        || when.second < 0
        || when.second > 59
        || !is_valid_date(when.year, when.month, when.day)
        || when
            .offset
            .is_some_and(|seconds| seconds.abs() >= 24 * 3600)
    {
        return None;
    }
    let stamp = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        when.year, when.month, when.day, when.hour, when.minute, when.second
    );
    let Some(offset) = when.offset else {
        return Some(stamp);
    };
    let sign = if offset < 0 { '-' } else { '+' };
    let magnitude = offset.abs();
    Some(format!(
        "{stamp}{sign}{:02}:{:02}",
        magnitude / 3600,
        (magnitude % 3600) / 60
    ))
}

/// `_parsedate_tz`: split the header on whitespace, take the five fields
/// `dd mm yy tm tz`, and read each one with CPython's tolerance for broken MUAs.
fn parsedate_fields(value: &str) -> Option<When> {
    if value.is_empty() {
        return None;
    }
    let mut data: Vec<String> = value.split_whitespace().map(str::to_string).collect();
    if data.is_empty() {
        return None;
    }
    // The FWS after the comma following the day of week is optional, so a weekday may be
    // `Mon,` on its own or `Mon,06` welded to the day; probed both, and a bare `Mon` too.
    if data[0].ends_with(',') || is_day_name(&data[0]) {
        data.remove(0);
    } else if let Some(comma) = data[0].rfind(',') {
        let day = data[0][comma + 1..].to_string();
        data[0] = day;
    }
    // RFC 850 form, `06-Jan-25`, deprecated but still sent.
    if data.len() == 3 {
        let stuff: Vec<String> = data[0].split('-').map(str::to_string).collect();
        if stuff.len() == 3 {
            let tail = data[1..].to_vec();
            data = stuff;
            data.extend(tail);
        }
    }
    // A zone welded to the clock, `12:00:00+0100`, is split off; with no zone a dummy empty
    // field is appended so the five-field read below still has its five.
    if data.len() == 4 {
        let clock_and_zone = data[3].clone();
        let cut = clock_and_zone
            .find('+')
            .or_else(|| clock_and_zone.find('-'))
            .filter(|index| *index > 0);
        match cut {
            Some(index) => {
                let clock = clock_and_zone[..index].to_string();
                let zone = clock_and_zone[index..].to_string();
                data[3] = clock;
                data.push(zone);
            }
            None => data.push(String::new()),
        }
    }
    if data.len() < 5 {
        return None;
    }
    data.truncate(5);
    let mut dd = data[0].clone();
    let mut mm = data[1].to_lowercase();
    let mut yy = data[2].clone();
    let mut tm = data[3].clone();
    let mut tz = data[4].clone();
    if dd.is_empty() || mm.is_empty() || yy.is_empty() {
        return None;
    }
    // `06 Jan` and `Jan 06` are both read: the month is whichever of the two the table knows.
    if !is_month_name(&mm) {
        let swapped = mm.clone();
        mm = dd.to_lowercase();
        dd = swapped;
        if !is_month_name(&mm) {
            return None;
        }
    }
    let mut month = i64::try_from(month_index(&mm)?).ok()? + 1;
    if month > 12 {
        month -= 12;
    }
    if dd.ends_with(',') {
        dd.pop()?;
    }
    // A clock in the year slot means the two were written the other way round.
    if let Some(colon) = yy.find(':')
        && colon > 0
    {
        std::mem::swap(&mut yy, &mut tm);
    }
    if yy.ends_with(',') {
        yy.pop()?;
        if yy.is_empty() {
            return None;
        }
    }
    if !yy.starts_with(|ch: char| ch.is_ascii_digit()) {
        std::mem::swap(&mut yy, &mut tz);
    }
    if tm.ends_with(',') {
        tm.pop()?;
    }
    let clock: Vec<&str> = tm.split(':').collect();
    let (hour, minute, second) = match clock.len() {
        2 => (clock[0], clock[1], "0"),
        3 => (clock[0], clock[1], clock[2]),
        // Some non-compliant MUAs use `.` to separate the clock (CPython's own comment).
        1 if clock[0].contains('.') => {
            let dotted: Vec<&str> = clock[0].split('.').collect();
            match dotted[..] {
                [h, m] => (h, m, "0"),
                [h, m, s] => (h, m, s),
                _ => return None,
            }
        }
        _ => return None,
    };
    let Ok(mut year) = yy.parse::<i64>() else {
        return None;
    };
    let Ok(day) = dd.parse::<i64>() else {
        return None;
    };
    let Ok(hour) = hour.parse::<i64>() else {
        return None;
    };
    let Ok(minute) = minute.parse::<i64>() else {
        return None;
    };
    let Ok(second) = second.parse::<i64>() else {
        return None;
    };
    if year < 100 {
        year = if year > 68 { year + 1900 } else { year + 2000 };
    }
    Some(When {
        year,
        month,
        day,
        hour,
        minute,
        second,
        offset: zone_offset(&tz),
    })
}

/// The zone field as seconds, `None` when the datetime stays naive. The table is tried first,
/// then `int()`, and the whole thing is looked up upper-cased — probed `GmT` → `+00:00`.
/// `-0000` is the one written-zero-that-means-naive (probe c).
fn zone_offset(zone: &str) -> Option<i64> {
    let name = zone.to_uppercase();
    let hundreds = named_zone_hundreds(&name).or_else(|| name.parse::<i64>().ok());
    if hundreds.is_none() && is_numeric_zone(&name) {
        // Too many digits for `i64`: CPython reads it and `timezone()` refuses it, which is a
        // `ValueError`, i.e. no date at all — a distinct answer from "not a zone".
        return Some(24 * 3600);
    }
    match hundreds {
        None => None,
        Some(0) => {
            if name.starts_with('-') {
                None
            } else {
                Some(0)
            }
        }
        Some(value) => {
            let sign = if value < 0 { -1 } else { 1 };
            let magnitude = value.abs();
            Some(sign * ((magnitude / 100) * 3600 + (magnitude % 100) * 60))
        }
    }
}

fn is_numeric_zone(zone: &str) -> bool {
    let digits = zone.strip_prefix(['+', '-']).unwrap_or(zone);
    !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
}

/// `email._parseaddr._timezones`, values in hundreds of an hour exactly as the table holds them
/// (probed on 3.11): `UT`, `UTC`, `GMT`, `Z` and the fourteen US names. `CET` is not in it.
fn named_zone_hundreds(zone: &str) -> Option<i64> {
    match zone {
        "UT" | "UTC" | "GMT" | "Z" => Some(0),
        "AST" => Some(-400),
        "ADT" => Some(-300),
        "EST" => Some(-500),
        "EDT" => Some(-400),
        "CST" => Some(-600),
        "CDT" => Some(-500),
        "MST" => Some(-700),
        "MDT" => Some(-600),
        "PST" => Some(-800),
        "PDT" => Some(-700),
        _ => None,
    }
}

/// `_daynames`, matched lower-case, exactly as CPython tests the first field.
fn is_day_name(name: &str) -> bool {
    ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].contains(&name.to_lowercase().as_str())
}

/// `_monthnames` in table order: the index plus one is the month, and an index past the twelve
/// abbreviations comes back twelve lower, so `september` (18) is month 7. Probed: the full
/// names work, `Sept` does not.
fn month_index(name: &str) -> Option<usize> {
    const MONTH_NAMES: [&str; 24] = [
        "jan",
        "feb",
        "mar",
        "apr",
        "may",
        "jun",
        "jul",
        "aug",
        "sep",
        "oct",
        "nov",
        "dec",
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    MONTH_NAMES.iter().position(|entry| *entry == name)
}

fn is_month_name(name: &str) -> bool {
    month_index(name).is_some()
}

/// The range `datetime(yy, mm, dd)` accepts — probed: `29 Feb 2024` is fine, `29 Feb 2023` and
/// `00 Jan` are not.
fn is_valid_date(year: i64, month: i64, day: i64) -> bool {
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
    };
    day <= days
}

// -- the JSON the IMAP lane hands the tool layer -----------------------------------------

/// v1 `_hdr` (`imap_handler.py:91`): `msg.get(name)`, empty string when the header is absent
/// or empty. Every value here has already been read the `policy.default` way — folded lines
/// joined, encoded-words decoded (probe a).
fn header_of(part: &Part<'_>, name: &str) -> String {
    header_value(&part.headers, name).unwrap_or("").to_string()
}

/// v1 `parse_headers` (`imap_handler.py:104`): the header block of a fetched message as the
/// JSON the IMAP lane returns. The key names are v1's, unchanged: `uid`, `message_id`,
/// `in_reply_to`, `subject`, `from_name`, `from_addr`, `to`, `date`, `has_unsubscribe`.
///
/// `Message-ID` and `In-Reply-To` are **not** stripped of their angle brackets, because v1
/// does not strip them (`imap_handler.py:109-110`) — the whole `<…>` form is what reaches the
/// JSON and what a later `In-Reply-To` match compares against.
#[must_use]
pub fn parse_headers(uid: i64, header_bytes: &[u8]) -> Value {
    let message = Part::from_wire(header_bytes);
    let (from_name, from_addr) = parse_addr(&header_of(&message, "From"));
    let mut out = Map::new();
    out.insert("uid".to_string(), Value::from(uid));
    out.insert(
        "message_id".to_string(),
        Value::from(header_of(&message, "Message-ID")),
    );
    out.insert(
        "in_reply_to".to_string(),
        Value::from(header_of(&message, "In-Reply-To")),
    );
    out.insert(
        "subject".to_string(),
        Value::from(header_of(&message, "Subject")),
    );
    out.insert("from_name".to_string(), Value::from(from_name));
    out.insert("from_addr".to_string(), Value::from(from_addr));
    out.insert("to".to_string(), Value::from(header_of(&message, "To")));
    out.insert(
        "date".to_string(),
        Value::from(safe_date(&header_of(&message, "Date"))),
    );
    // v1 `"List-Unsubscribe" in msg` (`imap_handler.py:116`) — presence of the header on the
    // top-level entity, which is where the message's own headers live.
    out.insert(
        "has_unsubscribe".to_string(),
        Value::from(header_value(&message.headers, "list-unsubscribe").is_some()),
    );
    Value::Object(out)
}

/// v1 `extract_body` (`imap_handler.py:152`): the `text/plain` parts of a message that are not
/// attachments, joined with `\n`. `text/html` is dropped and so is anything that is not a
/// string — a `message/rfc822` part's `get_content()` answers the inner message object, not
/// text, so it never enters the body (probe d).
pub fn extract_body(raw_bytes: &[u8]) -> Result<String, MailError> {
    let message = Part::from_wire(raw_bytes);
    let mut chunks: Vec<String> = Vec::new();
    for part in walk_parts(&message) {
        if part.is_attachment() || part.content_type() != "text/plain" {
            continue;
        }
        chunks.push(part.text()?);
    }
    Ok(chunks.join("\n"))
}

/// v1 `attachment_meta` (`imap_handler.py:178`): filename, byte size and MIME type of every
/// attachment part, computed without writing anything to disk. `attachment_{n}` is v1's
/// fallback name, `n` being the index **among the attachments**, not among the parts.
#[must_use]
pub fn attachment_meta(raw_bytes: &[u8]) -> Vec<Value> {
    let message = Part::from_wire(raw_bytes);
    walk_parts(&message)
        .into_iter()
        .filter(|part| part.is_attachment())
        .enumerate()
        .map(|(index, part)| {
            let mut out = Map::new();
            out.insert(
                "filename".to_string(),
                Value::from(
                    part.filename()
                        .unwrap_or_else(|| format!("attachment_{index}")),
                ),
            );
            out.insert(
                "size".to_string(),
                Value::from(i64::try_from(part.payload_bytes().len()).unwrap_or(i64::MAX)),
            );
            out.insert("mime".to_string(), Value::from(part.content_type()));
            Value::Object(out)
        })
        .collect()
}

/// v1 `extract_attachments` (`imap_handler.py:192`): write every attachment part into
/// `dest_dir` and return `path`, `filename`, `size`, `mime` for each.
///
/// The collision rule is v1's: the names already in the directory are collected **before** the
/// directory is created, then a name already taken becomes `stem_2.ext`, `stem_3.ext`, … and
/// each name just written is added to that set, so two identical attachment names in one
/// message land on separate files. The split is `os.path.splitext`, i.e. at the **last** dot
/// and never inside a run of leading dots (probe f): `a.tar.gz` → `a.tar` + `.gz`,
/// `.gitignore` → `.gitignore` + `""`.
///
/// A part whose name sanitises to nothing (v1's own case: `..`, or a name that is entirely
/// non-ASCII) becomes `attachment_{n}` plus the extension `mime_names::extension_for` guesses
/// for its content type — v1 `imap_handler.py:203-207`, the `mimetypes.guess_extension` call
/// this lane reuses.
pub fn extract_attachments(raw_bytes: &[u8], dest_dir: &Path) -> Result<Vec<Value>, MailError> {
    let message = Part::from_wire(raw_bytes);
    let mut existing: HashSet<String> = HashSet::new();
    if dest_dir.is_dir() {
        for entry in std::fs::read_dir(dest_dir)? {
            existing.insert(entry?.file_name().to_string_lossy().into_owned());
        }
    }
    std::fs::create_dir_all(dest_dir)?;
    let mut results: Vec<Value> = Vec::new();
    for (index, part) in walk_parts(&message)
        .into_iter()
        .filter(|part| part.is_attachment())
        .enumerate()
    {
        let mut name = safe_filename(&part.filename().unwrap_or_default());
        if name.is_empty() {
            name = format!("attachment_{index}");
            if let Some(extension) = extension_for(&part.content_type()) {
                name.push_str(extension);
            }
        }
        let (stem, extension) = splitext(&name);
        let mut candidate = name;
        let mut counter = 2_u32;
        while existing.contains(&candidate) {
            candidate = format!("{stem}_{counter}{extension}");
            counter += 1;
        }
        existing.insert(candidate.clone());
        let payload = part.payload_bytes();
        let path = dest_dir.join(&candidate);
        std::fs::write(&path, &payload)?;
        let mut out = Map::new();
        out.insert(
            "path".to_string(),
            Value::from(path.to_string_lossy().into_owned()),
        );
        out.insert("filename".to_string(), Value::from(candidate));
        out.insert(
            "size".to_string(),
            Value::from(i64::try_from(payload.len()).unwrap_or(i64::MAX)),
        );
        out.insert("mime".to_string(), Value::from(part.content_type()));
        results.push(Value::Object(out));
    }
    Ok(results)
}

// -- the name a file on disk gets --------------------------------------------------------

/// v1 `services/filename_utils.py:23` — `werkzeug.utils.secure_filename`, then the 255 cap
/// that keeps the extension. The cap is measured in characters, as Python measures it, and a
/// pathologically long "extension" is dropped rather than re-overflowing the cap
/// (`filename_utils.py:28-31`).
#[must_use]
pub fn safe_filename(name: &str) -> String {
    let mut name = secure_filename(name);
    if name.chars().count() > MAX_FILENAME_LEN {
        let (stem, extension) = splitext(&name);
        if extension.chars().count() >= MAX_FILENAME_LEN {
            return take_chars(&name, MAX_FILENAME_LEN);
        }
        name = format!(
            "{}{}",
            take_chars(&stem, MAX_FILENAME_LEN - extension.chars().count()),
            extension
        );
    }
    name
}

/// `werkzeug.utils.secure_filename` as probed (werkzeug installed in a throwaway venv, the
/// answer its 3.x line gives): normalise to NFKD, drop everything that is not ASCII, read path
/// separators as whitespace, join the whitespace runs with `_`, keep only `[A-Za-z0-9_.-]`,
/// then strip leading and trailing `.` and `_`. Probed: `Café report.pdf` → `Cafe_report.pdf`,
/// `../../etc/passwd` → `etc_passwd`, `..` → `""`, `""` → `""`, `....` → `""`,
/// `日本語.pdf` → `pdf`, `!@#$.pdf` → `pdf`, `  spaces  ` → `spaces`, `a\tb` → `a_b`,
/// `\x00null` → `null`, `--x--` → `--x--` (the dash is allowed in this version), and
/// `con`/`CON` are left alone (the Windows-device rule is gone in 3.x, and macOS never had it).
///
/// Divergence, recorded: there is no Unicode normaliser in the dependency set, so the NFKD step
/// is the Latin folding table in [`fold_to_ascii`] rather than the whole of Unicode. A
/// precomposed Latin letter folds the same way (`é` → `e`); a character outside that table and
/// outside ASCII is dropped, which is what `encode("ascii", "ignore")` would do after
/// normalisation anyway — only scripts with no Latin decomposition (`日本語`) lose more than
/// werkzeug does, and both end up with the extension alone.
#[must_use]
pub fn secure_filename(name: &str) -> String {
    // `for sep in os.sep, os.path.altsep: filename = filename.replace(sep, " ")` — on POSIX that
    // is `/` only (`os.path.altsep` is `None`), which is why a backslash is *removed* by the
    // character filter below rather than read as a separator (probed: `a<b.pdf>` → `ab.pdf` with
    // `<` a backslash, `a / b` → `a_b`, `C:x y.pdf` → `Cxy.pdf` with the `:` a backslash).
    let spaced: String = fold_to_ascii(name)
        .chars()
        .map(|ch| if ch == '/' { ' ' } else { ch })
        .collect();
    let joined: String = spaced.split_whitespace().collect::<Vec<&str>>().join("_");
    let kept: String = joined
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        .collect();
    kept.trim_matches(|ch: char| ch == '.' || ch == '_')
        .to_string()
}

/// The letters NFKD folds on to ASCII. The table was generated from CPython's own
/// `unicodedata.normalize("NFKD", ch).encode("ascii", "ignore")` over Latin-1 Supplement,
/// Latin Extended-A and the `ﬀ` ligature block, so a letter with no decomposition is absent
/// and therefore dropped — which is what the reference does too (`Øre.pdf` → `re.pdf`,
/// `straße.pdf` → `strae.pdf`, probed against werkzeug).
const FOLDS: &[(char, &str)] = &[
    ('\u{00AA}', "a"),
    ('\u{00BA}', "o"),
    ('\u{00C0}', "A"),
    ('\u{00C1}', "A"),
    ('\u{00C2}', "A"),
    ('\u{00C3}', "A"),
    ('\u{00C4}', "A"),
    ('\u{00C5}', "A"),
    ('\u{00C7}', "C"),
    ('\u{00C8}', "E"),
    ('\u{00C9}', "E"),
    ('\u{00CA}', "E"),
    ('\u{00CB}', "E"),
    ('\u{00CC}', "I"),
    ('\u{00CD}', "I"),
    ('\u{00CE}', "I"),
    ('\u{00CF}', "I"),
    ('\u{00D1}', "N"),
    ('\u{00D2}', "O"),
    ('\u{00D3}', "O"),
    ('\u{00D4}', "O"),
    ('\u{00D5}', "O"),
    ('\u{00D6}', "O"),
    ('\u{00D9}', "U"),
    ('\u{00DA}', "U"),
    ('\u{00DB}', "U"),
    ('\u{00DC}', "U"),
    ('\u{00DD}', "Y"),
    ('\u{00E0}', "a"),
    ('\u{00E1}', "a"),
    ('\u{00E2}', "a"),
    ('\u{00E3}', "a"),
    ('\u{00E4}', "a"),
    ('\u{00E5}', "a"),
    ('\u{00E7}', "c"),
    ('\u{00E8}', "e"),
    ('\u{00E9}', "e"),
    ('\u{00EA}', "e"),
    ('\u{00EB}', "e"),
    ('\u{00EC}', "i"),
    ('\u{00ED}', "i"),
    ('\u{00EE}', "i"),
    ('\u{00EF}', "i"),
    ('\u{00F1}', "n"),
    ('\u{00F2}', "o"),
    ('\u{00F3}', "o"),
    ('\u{00F4}', "o"),
    ('\u{00F5}', "o"),
    ('\u{00F6}', "o"),
    ('\u{00F9}', "u"),
    ('\u{00FA}', "u"),
    ('\u{00FB}', "u"),
    ('\u{00FC}', "u"),
    ('\u{00FD}', "y"),
    ('\u{00FF}', "y"),
    ('\u{0100}', "A"),
    ('\u{0101}', "a"),
    ('\u{0102}', "A"),
    ('\u{0103}', "a"),
    ('\u{0104}', "A"),
    ('\u{0105}', "a"),
    ('\u{0106}', "C"),
    ('\u{0107}', "c"),
    ('\u{0108}', "C"),
    ('\u{0109}', "c"),
    ('\u{010A}', "C"),
    ('\u{010B}', "c"),
    ('\u{010C}', "C"),
    ('\u{010D}', "c"),
    ('\u{010E}', "D"),
    ('\u{010F}', "d"),
    ('\u{0112}', "E"),
    ('\u{0113}', "e"),
    ('\u{0114}', "E"),
    ('\u{0115}', "e"),
    ('\u{0116}', "E"),
    ('\u{0117}', "e"),
    ('\u{0118}', "E"),
    ('\u{0119}', "e"),
    ('\u{011A}', "E"),
    ('\u{011B}', "e"),
    ('\u{011C}', "G"),
    ('\u{011D}', "g"),
    ('\u{011E}', "G"),
    ('\u{011F}', "g"),
    ('\u{0120}', "G"),
    ('\u{0121}', "g"),
    ('\u{0122}', "G"),
    ('\u{0123}', "g"),
    ('\u{0124}', "H"),
    ('\u{0125}', "h"),
    ('\u{0128}', "I"),
    ('\u{0129}', "i"),
    ('\u{012A}', "I"),
    ('\u{012B}', "i"),
    ('\u{012C}', "I"),
    ('\u{012D}', "i"),
    ('\u{012E}', "I"),
    ('\u{012F}', "i"),
    ('\u{0130}', "I"),
    ('\u{0132}', "IJ"),
    ('\u{0133}', "ij"),
    ('\u{0134}', "J"),
    ('\u{0135}', "j"),
    ('\u{0136}', "K"),
    ('\u{0137}', "k"),
    ('\u{0139}', "L"),
    ('\u{013A}', "l"),
    ('\u{013B}', "L"),
    ('\u{013C}', "l"),
    ('\u{013D}', "L"),
    ('\u{013E}', "l"),
    ('\u{013F}', "L"),
    ('\u{0140}', "l"),
    ('\u{0143}', "N"),
    ('\u{0144}', "n"),
    ('\u{0145}', "N"),
    ('\u{0146}', "n"),
    ('\u{0147}', "N"),
    ('\u{0148}', "n"),
    ('\u{0149}', "n"),
    ('\u{014C}', "O"),
    ('\u{014D}', "o"),
    ('\u{014E}', "O"),
    ('\u{014F}', "o"),
    ('\u{0150}', "O"),
    ('\u{0151}', "o"),
    ('\u{0154}', "R"),
    ('\u{0155}', "r"),
    ('\u{0156}', "R"),
    ('\u{0157}', "r"),
    ('\u{0158}', "R"),
    ('\u{0159}', "r"),
    ('\u{015A}', "S"),
    ('\u{015B}', "s"),
    ('\u{015C}', "S"),
    ('\u{015D}', "s"),
    ('\u{015E}', "S"),
    ('\u{015F}', "s"),
    ('\u{0160}', "S"),
    ('\u{0161}', "s"),
    ('\u{0162}', "T"),
    ('\u{0163}', "t"),
    ('\u{0164}', "T"),
    ('\u{0165}', "t"),
    ('\u{0168}', "U"),
    ('\u{0169}', "u"),
    ('\u{016A}', "U"),
    ('\u{016B}', "u"),
    ('\u{016C}', "U"),
    ('\u{016D}', "u"),
    ('\u{016E}', "U"),
    ('\u{016F}', "u"),
    ('\u{0170}', "U"),
    ('\u{0171}', "u"),
    ('\u{0172}', "U"),
    ('\u{0173}', "u"),
    ('\u{0174}', "W"),
    ('\u{0175}', "w"),
    ('\u{0176}', "Y"),
    ('\u{0177}', "y"),
    ('\u{0178}', "Y"),
    ('\u{0179}', "Z"),
    ('\u{017A}', "z"),
    ('\u{017B}', "Z"),
    ('\u{017C}', "z"),
    ('\u{017D}', "Z"),
    ('\u{017E}', "z"),
    ('\u{017F}', "s"),
    ('\u{FB00}', "ff"),
    ('\u{FB01}', "fi"),
    ('\u{FB02}', "fl"),
    ('\u{FB03}', "ffi"),
    ('\u{FB04}', "ffl"),
    ('\u{FB05}', "st"),
    ('\u{FB06}', "st"),
];

/// NFKD-then-`encode("ascii", "ignore")` for the scripts mail carries: a mapped letter folds,
/// a NUL goes (werkzeug's strip expression drops it, so `\x00null` → `null`), and any other
/// non-ASCII character goes with it.
fn fold_to_ascii(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii() {
            out.push(ch);
            continue;
        }
        if let Some((_, folded)) = FOLDS.iter().find(|(from, _)| *from == ch) {
            out.push_str(folded);
        }
    }
    out
}

/// The first `count` characters — Python's slice, which counts code points, not bytes.
fn take_chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

/// `os.path.splitext` (`imap_handler.py:208`): the split is at the last dot, and a name whose
/// every leading character up to that dot is a dot has no extension at all (probe f:
/// `noext` → `("noext", "")`, `.gitignore` → `(".gitignore", "")`, `a.tar.gz` →
/// `("a.tar", ".gz")`, `a.` → `("a", ".")`).
fn splitext(name: &str) -> (String, String) {
    let Some(at) = name.rfind('.') else {
        return (name.to_string(), String::new());
    };
    if name[..at].chars().all(|ch| ch == '.') {
        return (name.to_string(), String::new());
    }
    (name[..at].to_string(), name[at..].to_string())
}

// -- tests ------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    /// A scratch directory under the system temp dir, named after the test and the process,
    /// cleared before use. Nothing in these tests blocks: no locks, no network, no threads.
    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("chalie_mime_body_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn finish(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    fn names(rows: &[Value]) -> Vec<&str> {
        rows.iter()
            .map(|row| row["filename"].as_str().unwrap())
            .collect()
    }

    // --- probe a: what `str(msg["Subject"])` answers under `email.policy.default` -------

    #[test]
    fn encoded_words_decode_in_the_header_block() {
        let message = Part::from_wire(
            b"Subject: =?utf-8?q?Caf=C3=A9_Morning?=\r\nX-B64: =?utf-8?b?TGFjdGdld29jaGhl?= \r\n\r\nb",
        );
        // `_hdr` (`imap_handler.py:91`) is `str(msg.get(name))`, and `policy.default`
        // (`imap_handler.py:96`) decodes encoded-words on the way out.
        assert_eq!(
            header_value(&message.headers, "subject"),
            Some("Café Morning")
        );
        // The trailing space after the encoded-word survives; `_` inside `Q` is a space.
        assert_eq!(
            header_value(&message.headers, "x-b64"),
            Some("Lactgewochhe ")
        );
    }

    #[test]
    fn malformed_encoded_words_stay_literal() {
        for (raw, want) in [
            ("=?utf-8?b?YWJj", "=?utf-8?b?YWJj"),
            ("=?utf-8?x?abc?=", "=?utf-8?x?abc?="),
            ("=?utf-8?q?a?b?=", "=?utf-8?q?a?b?="),
            ("=?utf-8??x?=", "=?utf-8??x?="),
            ("=?utf-16?b?YQBi?=", "=?utf-16?b?YQBi?="),
            ("= [bad] =?", "= [bad] =?"),
            ("=?utf-8?q?", "=?utf-8?q?"),
            // Probed: text before a word is kept verbatim and the word after it still
            // decodes, so `=8==?utf-8?q?a?=` arrives as `=8=a`.
            ("=8==?utf-8?q?a?=", "=8=a"),
            ("=?utf-8?Q?broken?=", "broken"),
        ] {
            let wire = format!("Subject: {raw}\r\n\r\nb");
            let message = Part::from_wire(wire.as_bytes());
            assert_eq!(
                header_value(&message.headers, "subject"),
                Some(want),
                "for {raw}"
            );
        }
    }

    #[test]
    fn an_unknown_charset_falls_back_but_an_unknown_encoding_loses_the_word() {
        for raw in ["=?nope?q?caf=C3=A9?=", "=?unknown-8bit?q?caf=C3=A9?="] {
            let wire = format!("Subject: {raw}\r\n\r\nb");
            let message = Part::from_wire(wire.as_bytes());
            assert_eq!(
                header_value(&message.headers, "subject"),
                Some("café"),
                "for {raw}"
            );
        }
        // A real utf-16 word decodes; a decode failure leaves the word literal.
        let message = Part::from_wire(b"Subject: =?utf-16?b?KgA3AD8A?=\r\n\r\nb");
        assert_eq!(header_value(&message.headers, "subject"), Some("*7?"));
        // `charset` in the *encoding* slot is not base64 and not Q: CPython has no codec by
        // that name, so the whole word stays verbatim on the wire (probed) — which is the other
        // half of the rule: an unknown *charset* falls back to utf-8, an unknown *encoding*
        // loses the word.
        let message = Part::from_wire(b"Subject: =?utf-8?charset?caf%C3%A9?=\r\n\r\nb");
        assert_eq!(
            header_value(&message.headers, "subject"),
            Some("=?utf-8?charset?caf%C3%A9?=")
        );
        // A Q-word whose bytes are not valid utf-8 keeps the replacement character.
        let message = Part::from_wire(b"Subject: =?utf-8?q?foo_=92_bar?=\r\n\r\nb");
        assert_eq!(
            header_value(&message.headers, "subject"),
            Some("foo \u{FFFD} bar")
        );
    }

    #[test]
    fn folded_headers_unfold_into_one_value() {
        let message = Part::from_wire(
            b"Subject: =?utf-8?Q?caf=C3=A9?=\r\n =20morning\r\nX-Long: one\r\n  two\r\n\tthree\r\nTo: a@b.c,\r\n d@e.f\r\n\r\nbody",
        );
        // The CRLF of a continuation line goes and its whitespace stays; `=20morning` is not an
        // encoded-word, so it stays literal inside the unfolded value.
        assert_eq!(
            header_value(&message.headers, "subject"),
            Some("café =20morning")
        );
        assert_eq!(
            header_value(&message.headers, "x-long"),
            Some("one  two\tthree")
        );
        assert_eq!(header_value(&message.headers, "to"), Some("a@b.c, d@e.f"));
        assert_eq!(message.parts.len(), 0);
        assert_eq!(message.raw_body(), b"body");
    }

    #[test]
    fn a_split_encoded_word_is_not_rejoined_into_one_word() {
        // CPython answers `caf= é` here, not `café`: folding puts the continuation space inside
        // the word and RFC 2047 forbids a space in the encoded-text, so it stays literal.
        let message = Part::from_wire(b"Subject: =?utf-8?Q?caf=\r\n =C3=A9?=\r\n\r\nb");
        assert_eq!(header_value(&message.headers, "subject"), Some("caf= é"));
    }

    #[test]
    fn whitespace_between_two_encoded_words_is_dropped() {
        let message = Part::from_wire(
            b"Subject: =?utf-8?q?one?=\r\n =?utf-8?q?two?=\r\nX-B: =?utf-8?q?a?=  =?utf-8?q?d?=\r\nX-C: a =?utf-8?q?b?= c\r\n\r\nb",
        );
        assert_eq!(header_value(&message.headers, "subject"), Some("onetwo"));
        assert_eq!(header_value(&message.headers, "x-b"), Some("ad"));
        assert_eq!(header_value(&message.headers, "x-c"), Some("a b c"));
    }

    #[test]
    fn a_non_header_line_ends_the_block_and_leads_the_body() {
        // Probed: `Subject: a\nbody line\nmore\n` gives Subject `a` and body
        // `body line\r\nmore\r\n` — a line that is neither a header nor a continuation is where
        // the body starts, and the original line endings are kept.
        let message = Part::from_wire(b"Subject: a\r\nbody line\nmore\r\n");
        assert_eq!(header_value(&message.headers, "subject"), Some("a"));
        assert_eq!(message.raw_body(), b"body line\nmore\r\n");
    }

    #[test]
    fn a_header_value_with_an_embedded_colon_survives() {
        // Probed: `X-Ugly: a: b; c=d` stays one header and does not upset Content-Type.
        let message = Part::from_wire(b"X-Ugly: a: b; c=d\r\nContent-Type: text/plain\r\n\r\nb");
        assert_eq!(header_value(&message.headers, "x-ugly"), Some("a: b; c=d"));
        assert_eq!(message.content_type(), "text/plain");
    }

    #[test]
    fn a_leading_blank_line_is_a_block_of_nothing() {
        // Probed: the first blank line closes a header block of nothing, so the headers are
        // empty and the body is everything after that line break — `b'Subject: a\r\n\r\nb'`,
        // the whole rest of the wire including what looks like a header.
        let message = Part::from_wire(b"\r\nSubject: a\r\n\r\nb");
        assert!(message.headers.is_empty());
        assert_eq!(message.raw_body(), b"Subject: a\r\n\r\nb");
        assert_eq!(message.content_type(), "text/plain");
    }

    // --- probe b: `email.utils.parseaddr` -----------------------------------------------

    #[test]
    fn parseaddr_shape() {
        let cases = [
            ("Name <a@b.c>", ("Name", "a@b.c")),
            ("a@b.c", ("", "a@b.c")),
            ("A <a@b.c>, B <c@d.e>", ("", "")),
            ("\"Doe, J.\" <a@b.c>", ("Doe, J.", "a@b.c")),
            ("Doe, J. <a@b.c>", ("", "")),
            ("a@b.c (Name)", ("Name", "a@b.c")),
            ("plain text only", ("", "plain")),
            ("a@b.c;", ("", "")),
            ("a@b.c <>", ("", "")),
            ("From: a@b.c", ("", "a@b.c")),
            ("a@b.c)", ("", "")),
            ("<a@b.c>", ("", "a@b.c")),
            ("  Name  <a@b.c>  ", ("Name", "a@b.c")),
            ("a@b.c (one) (two)", ("one two", "a@b.c")),
            ("(note) a@b.c", ("note", "a@b.c")),
            ("a@b.c (unclosed", ("", "")),
            ("A B <x@y.z>", ("A B", "x@y.z")),
            ("Ünicode Name <a@b.c>", ("Ünicode Name", "a@b.c")),
            ("ünicode@b.c", ("", "ünicode@b.c")),
        ];
        for (field, (name, address)) in cases {
            let got = parse_addr(field);
            assert_eq!(
                got,
                (name.to_string(), address.to_string()),
                "for {field:?}"
            );
        }
    }

    #[test]
    fn parseaddr_on_an_empty_or_comment_only_field() {
        assert_eq!(parse_addr(""), (String::new(), String::new()));
        // Probed: a comment with no address is not a display name either — `('', '')`. The
        // comment only becomes a name once there is an address to hang it on.
        assert_eq!(
            parse_addr("(just a comment)"),
            (String::new(), String::new())
        );
        assert_eq!(parse_addr("   "), (String::new(), String::new()));
        assert_eq!(
            parse_addr("a@b.c (comment)"),
            ("comment".to_string(), "a@b.c".to_string())
        );
        assert_eq!(
            parse_addr("Joe <joe@example.org> (work)"),
            ("Joe".to_string(), "joe@example.org".to_string())
        );
    }

    // --- probe c: `parsedate_to_datetime` and the empty-string rule ---------------------

    #[test]
    fn safe_date_is_empty_for_every_failure() {
        for bogus in [
            "",
            "not a date",
            "Mon, 06 Jan 2025",
            "2025-01-06T12:00:00Z",
            "Mon, 32 Jan 2025 12:00:00 +0100",
            "Mon, 06 Feb 2025 30:00:00 +0100",
            "Mon, 06 Jun 2025 12:61:00 +0100",
            "Mon, 06 Jan 2025 12:00:00 +9999",
            "Mon, 06 Jan 2025 12:00:00 +2400",
            "Mon, 06 Jan 2025 12:00:00 -2400",
            "Mon, 06 Jan 2025 24:00:00 +0100",
            "Mon, 06 Jun 2025 12:00:60 +0100",
            "Mon, 29 Feb 2023 12:00:00 +0100",
            "Mon, 00 Jan 2025 12:00:00 +0100",
            "Mon, 06 Jan 2025 12:00:00.500 +0100",
            "Mon, 06 Jam 2025 12:00:00 +0100",
            "Mon, 06 Sept 2025 09:41:00 +0100",
            "   ",
        ] {
            assert_eq!(safe_date(bogus), "", "for {bogus:?}");
        }
    }

    #[test]
    fn safe_date_formats_isoformat_including_the_missing_offset() {
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        // No zone at all → a naive datetime → `isoformat()` has no offset (probe c).
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00"),
            "2025-01-06T12:00:00"
        );
        // A named zone Python does not know is not part of the parsed value at all.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 CET"),
            "2025-01-06T12:00:00"
        );
        // `+0000` is not naive: it is UTC, and Python renders it as +00:00.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 +0000"),
            "2025-01-06T12:00:00+00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 GMT"),
            "2025-01-06T12:00:00+00:00"
        );
        // Python's `_timezones` table is looked up case-insensitively, so `GmT` is a zone.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 GmT"),
            "2025-01-06T12:00:00+00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 07:00:00 EST"),
            "2025-01-06T07:00:00-05:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 07:00:00 EDT"),
            "2025-01-06T07:00:00-04:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 Z"),
            "2025-01-06T12:00:00+00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 UT"),
            "2025-01-06T12:00:00+00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 UTC"),
            "2025-01-06T12:00:00+00:00"
        );
        // The zone goes through `int()`, so it is hundreds of an hour: `+010` is ten of them,
        // i.e. ten minutes (probe c, and the reason a sloppy MUA date is kept rather than lost).
        assert_eq!(
            safe_date("Thu, 06 Nov 2025 12:00:00 +010"),
            "2025-11-06T12:00:00+00:10"
        );
        assert_eq!(
            safe_date("Thu, 06 Nov 2025 12:00:00 -0130"),
            "2025-11-06T12:00:00-01:30"
        );
        // The colon form is neither an int nor a table name, so it is no zone at all.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 +01:00"),
            "2025-01-06T12:00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 +1:00"),
            "2025-01-06T12:00:00"
        );
        // A zone slot that is a name and a zone in one field is still just a name.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 CET, +0100"),
            "2025-01-06T12:00:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 CEST"),
            "2025-01-06T12:00:00"
        );
        // The weekday is optional, may be welded to the day, and fields past the zone are thrown
        // away — all probed, all reasons a real mailbox's dates survive.
        assert_eq!(
            safe_date("06 Jan 2025 12:00:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon,06 Jan 2025 12:00:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00 +0100 extra junk"),
            "2025-01-06T12:00:00+01:00"
        );
        // The RFC 850 form and the day/month swap.
        assert_eq!(
            safe_date("Sun, 06-Jan-25 12:00:00 GMT"),
            "2025-01-06T12:00:00+00:00"
        );
        assert_eq!(
            safe_date("Jan 06 2025 12:00:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("6 Jan 2025 12:00:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        // A two-part clock gets seconds `00`, a dot-separated clock is accepted, a zone welded to
        // the clock is split off it, and a trailing comma on the clock is dropped.
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12.00.00 +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00+0100"),
            "2025-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 2025 12:00:00, +0100"),
            "2025-01-06T12:00:00+01:00"
        );
        // A real leap day, and an offset of a whole thirteen hours.
        assert_eq!(
            safe_date("Mon, 29 Feb 2024 12:00:00 +0100"),
            "2024-02-29T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Fri, 25 Dec 2026 00:00:00 +1300"),
            "2026-12-25T00:00:00+13:00"
        );
    }

    #[test]
    fn two_digit_years_and_the_full_month_name() {
        assert_eq!(
            safe_date("Mon, 06 Jan 26 12:00:00 +0100"),
            "2026-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 99 12:00:00 +0100"),
            "1999-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 70 12:00:00 +0100"),
            "1970-01-06T12:00:00+01:00"
        );
        // Probed, and the reason the fold is `> 68` rather than a symmetric window: `69` is
        // 1969 while `68` is 2068.
        assert_eq!(
            safe_date("Mon, 06 Jan 69 12:00:00 +0100"),
            "1969-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 Jan 68 12:00:00 +0100"),
            "2068-01-06T12:00:00+01:00"
        );
        assert_eq!(
            safe_date("Mon, 06 December 2025 09:41:00 +0100"),
            "2025-12-06T09:41:00+01:00"
        );
        // `-0000` is the one written zero that means "UTC, but I do not know the source zone":
        // the datetime is naive and `isoformat()` writes no offset at all (probe c), unlike the
        // `+0000` above.
        assert_eq!(
            safe_date("Tue, 10 Dec 2024 23:59:59 -0000"),
            "2024-12-10T23:59:59"
        );
        assert_eq!(
            safe_date("Mon, 06 September 2025 09:41:00 +0100"),
            "2025-09-06T09:41:00+01:00"
        );
    }

    // --- probes d, h, i, j: the part tree ----------------------------------------------

    const NESTED: &[u8] = b"Content-Type: multipart/mixed; boundary=\"OUT\"\r\n\
        \r\n\
        preamble that is not a part\r\n\
        --OUT\r\n\
        Content-Type: multipart/alternative; boundary=\"IN\"\r\n\
        \r\n\
        --IN\r\n\
        Content-Type: text/plain; charset=utf-8\r\n\
        \r\n\
        plain body\r\n\
        --IN\r\n\
        Content-Type: text/html; charset=utf-8\r\n\
        \r\n\
        <p>html</p>\r\n\
        --IN--\r\n\
        --OUT\r\n\
        Content-Type: application/pdf\r\n\
        Content-Transfer-Encoding: base64\r\n\
        Content-Disposition: attachment; filename=\"doc.pdf\"\r\n\
        \r\n\
        SlBWVw==\r\n\
        --OUT--\r\n\
        epilogue that is not a part";

    #[test]
    fn walk_is_depth_first_over_the_entity_tree() {
        let kinds: Vec<String> = walk_parts(&Part::from_wire(NESTED))
            .iter()
            .map(|part| part.content_type())
            .collect();
        assert_eq!(
            kinds,
            vec![
                "multipart/mixed",
                "multipart/alternative",
                "text/plain",
                "text/html",
                "application/pdf"
            ]
        );
    }

    #[test]
    fn extract_body_keeps_plain_and_drops_html() {
        // probe d: v1 returns the text/plain parts joined with `\n`.
        assert_eq!(extract_body(NESTED).unwrap(), "plain body");
    }

    #[test]
    fn preamble_and_epilogue_are_not_parts_and_the_closing_boundary_needs_no_crlf() {
        let message = Part::from_wire(NESTED);
        assert_eq!(message.parts.len(), 2);
        let closing = b"Content-Type: multipart/mixed; boundary=Z\r\n\r\n--Z\r\n\
            Content-Type: text/plain\r\n\r\none\r\n--Z--";
        assert_eq!(Part::from_wire(closing).parts.len(), 1);
        assert_eq!(extract_body(closing).unwrap(), "one");
    }

    #[test]
    fn a_quoted_boundary_and_a_boundary_with_spaces_work() {
        let wire = b"Content-Type: multipart/mixed; boundary=\"x y\"\r\n\r\n--x y\r\n\
            Content-Type: text/plain\r\n\r\nhi\r\n--x y--";
        assert_eq!(Part::from_wire(wire).parts.len(), 1);
        assert_eq!(extract_body(wire).unwrap(), "hi");
    }

    #[test]
    fn an_empty_boundary_makes_no_children() {
        // CPython treats a zero-length boundary parameter as no boundary at all.
        let wire = b"Content-Type: multipart/mixed; boundary=\"\"\r\n\r\n--\r\nx\r\n--\r\n";
        let message = Part::from_wire(wire);
        assert_eq!(message.parts.len(), 0);
        assert_eq!(message.content_type(), "multipart/mixed");
        assert!(extract_body(wire).unwrap().is_empty());
    }

    #[test]
    fn a_top_level_body_keeps_its_trailing_terminator_but_a_child_loses_the_one_before_its_boundary()
     {
        // probe h: `get_payload()` of a single-part message keeps the trailing CRLF, the body of
        // a child does not keep the break that sits in front of its boundary line.
        assert_eq!(
            Part::from_wire(b"Content-Type: text/plain\r\n\r\nhi\r\n").raw_body(),
            b"hi\r\n"
        );
        let nested = b"Content-Type: multipart/mixed; boundary=Z\r\n\r\n--Z\r\n\
            Content-Type: text/plain\r\n\r\nhi\r\n--Z--";
        assert_eq!(Part::from_wire(nested).parts[0].raw_body(), b"hi");
        assert_eq!(extract_body(nested).unwrap(), "hi");
    }

    #[test]
    fn a_name_without_a_disposition_is_an_attachment_and_leaves_the_body() {
        // probe e: `is_attachment()` is False here, but v1's `_is_attachment`
        // (`imap_handler.py:140-148`) also tests `get_filename()`, so the part is dropped from
        // the body and counted as an attachment.
        let wire = b"Content-Type: text/plain; name=\"note.txt\"\r\n\r\ninline note\r\n";
        let message = Part::from_wire(wire);
        assert!(!message.is_attachment_header());
        assert!(message.is_attachment());
        assert_eq!(message.filename().as_deref(), Some("note.txt"));
        assert!(extract_body(wire).unwrap().is_empty());
        assert_eq!(attachment_meta(wire).len(), 1);
    }

    #[test]
    fn a_disposition_comment_does_not_change_the_disposition() {
        // probe i: `get_content_disposition()` keeps the comment, `is_attachment()` reads the
        // decoded value and does not see it.
        let message = Part::from_wire(
            b"Content-Type: text/plain\r\nContent-Disposition: ATTACHMENT(x)\r\n\r\nhi\r\n",
        );
        assert_eq!(
            content_disposition_of(&message.headers).as_deref(),
            Some("attachment(x)")
        );
        assert!(message.is_attachment_header());
    }

    #[test]
    fn inline_disposition_is_not_a_disposition_attachment_but_is_still_saved() {
        let wire = b"Content-Type: multipart/mixed; boundary=Z\r\n\r\n--Z\r\n\
            Content-Type: image/png\r\nContent-Disposition: inline; filename=\"a.png\"\r\n\
            Content-Transfer-Encoding: base64\r\n\r\nYQ==\r\n--Z--";
        let message = Part::from_wire(wire);
        assert!(!message.parts[0].is_attachment_header());
        assert!(message.parts[0].is_attachment());
        assert_eq!(attachment_meta(wire).len(), 1);
    }

    #[test]
    fn a_filename_prefers_content_disposition_and_either_header_works() {
        // probe j: `get_filename()` tries Content-Disposition first, then Content-Type, and the
        // parameter name is matched case-insensitively.
        let both = Part::from_wire(
            b"Content-Type: application/pdf; name=outer.pdf\r\n\
              Content-Disposition: attachment; filename=inner.pdf\r\n\r\nx",
        );
        assert_eq!(both.filename().as_deref(), Some("inner.pdf"));
        let only_ct = Part::from_wire(b"Content-Type: application/pdf; name=outer.pdf\r\n\r\nx");
        assert_eq!(only_ct.filename().as_deref(), Some("outer.pdf"));
        let only_upper = Part::from_wire(
            b"Content-Type: application/pdf; NAME=Upper.PDF\r\n\
              Content-Disposition: attachment\r\n\r\nx",
        );
        assert_eq!(only_upper.filename().as_deref(), Some("Upper.PDF"));
        let no_name_on_the_right_header =
            Part::from_wire(b"Content-Disposition: attachment; NAME=only\r\n\r\nx");
        assert_eq!(no_name_on_the_right_header.filename(), None);
    }

    #[test]
    fn a_quoted_parameter_may_hold_a_semicolon_and_a_space() {
        let message = Part::from_wire(
            b"Content-Type: application/octet-stream; name=\"a;b.txt\"; x=y\r\n\r\nx",
        );
        assert_eq!(message.filename().as_deref(), Some("a;b.txt"));
    }

    #[test]
    fn the_single_form_rfc2231_name_is_percent_decoded() {
        // Probed: `get_filename()` reads `name` from Content-Type and `filename` from
        // Content-Disposition, so the RFC 2231 form has to be on the header that carries it —
        // `filename*` on Content-Type is not a filename at all.
        let on_content_type =
            Part::from_wire(b"Content-Type: application/pdf; name*=UTF-8''caf%C3%A9.pdf\r\n\r\nx");
        assert_eq!(on_content_type.filename().as_deref(), Some("café.pdf"));
        let on_disposition = Part::from_wire(
            b"Content-Type: application/pdf\r\nContent-Disposition: attachment; \
              filename*=UTF-8''caf%C3%A9.pdf\r\n\r\nx",
        );
        assert_eq!(on_disposition.filename().as_deref(), Some("café.pdf"));
        let wrong_header =
            Part::from_wire(b"Content-Type: application/pdf; filename*=UTF-8''a.pdf\r\n\r\nx");
        assert_eq!(wrong_header.filename(), None);
        // Probed too: a `%` escape cut in half across a chunk boundary is *not* stitched back
        // together, an un-escapable sequence is left verbatim, and a series of one chunk
        // reassembles on its own.
        let continuation = Part::from_wire(
            b"Content-Disposition: attachment; filename*=UTF-8''caf%C3%A9.pdf\r\n\r\nx",
        );
        assert_eq!(continuation.filename().as_deref(), Some("café.pdf"));
        let split = Part::from_wire(
            b"Content-Disposition: attachment; filename*0*=UTF-8''caf%C3; filename*1*=A9.pdf\r\n\r\nx",
        );
        assert_eq!(split.filename().as_deref(), Some("caf\u{FFFD}A9.pdf"));
        let unescaped =
            Part::from_wire(b"Content-Disposition: attachment; filename*=UTF-8''a%sb.pdf\r\n\r\nx");
        assert_eq!(unescaped.filename().as_deref(), Some("a%sb.pdf"));
        let lone_chunk =
            Part::from_wire(b"Content-Disposition: attachment; filename*0*=UTF-8''a.pdf\r\n\r\nx");
        assert_eq!(lone_chunk.filename().as_deref(), Some("a.pdf"));
    }

    #[test]
    fn transfer_encodings_decode_and_an_unknown_one_is_left_verbatim() {
        // probe e: `base64` and `quoted-printable` decode; a CTE Python has no codec for raises
        // `LookupError` in v1 and answers the payload untouched here (module doc, divergence).
        let b64 =
            b"Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\naGVsbG8=\r\n";
        assert_eq!(
            Part::from_wire(b64).payload().as_deref(),
            Some(&b"hello"[..])
        );
        // `decode_b` leaves a payload with 1 mod 4 alphabet characters undecoded.
        let bad = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\nnot base64!!\r\n";
        assert_eq!(
            Part::from_wire(bad).payload().as_deref(),
            Some(&b"not base64!!"[..])
        );
        let qp = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
            soft=\r\nbreak=20x=zz\r\n";
        assert_eq!(
            Part::from_wire(qp).payload().as_deref(),
            Some(&b"softbreak x=zz\r\n"[..])
        );
        let unknown =
            b"Content-Type: text/plain\r\nContent-Transfer-Encoding: x-weird\r\n\r\nleft alone";
        assert_eq!(
            Part::from_wire(unknown).payload().as_deref(),
            Some(&b"left alone"[..])
        );
        // A multipart part is a container: v1's `_part_payload_bytes` raises `KeyError` on it.
        assert_eq!(Part::from_wire(NESTED).payload(), None);
    }

    #[test]
    fn a_message_rfc822_part_has_no_text_payload_but_its_own_wire_bytes() {
        // probe e and p33: `get_payload(decode=True)` answers `None` for `message/rfc822`, which
        // is why v1 falls back to the whole inner message (`imap_handler.py:173-174`), and
        // `walk()` *does* descend into it, so its text/plain becomes part of the body.
        let wire = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n--OUT\r\n\
            Content-Type: message/rfc822\r\n\r\nReturn-Path: <x@y.z>\r\nSubject: inner\r\n\
            Content-Type: text/plain\r\n\r\ninner body\r\n--OUT--";
        let message = Part::from_wire(wire);
        assert_eq!(message.parts.len(), 1);
        let rfc822 = &message.parts[0];
        assert_eq!(rfc822.content_type(), "message/rfc822");
        assert_eq!(rfc822.payload(), None);
        assert_eq!(rfc822.parts.len(), 1);
        assert_eq!(rfc822.parts[0].content_type(), "text/plain");
        assert_eq!(rfc822.parts[0].raw_body(), b"inner body");
        assert_eq!(rfc822.payload_bytes(), rfc822.parts[0].raw);
        assert_eq!(extract_body(wire).unwrap(), "inner body");
        assert_eq!(walk_parts(&message).len(), 3);
        // A `message/rfc822` carrying a `base64` CTE is still handed over undecoded.
        let encoded = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n--OUT\r\n\
            Content-Type: message/rfc822\r\nContent-Transfer-Encoding: base64\r\n\r\naGVsbG8=\r\n\
            --OUT--";
        let encoded = Part::from_wire(encoded);
        // Probed: the child loses the line break in front of its closing boundary, and a body
        // with no header line in it is a body, not a header block.
        assert_eq!(encoded.parts[0].parts[0].raw_body(), b"aGVsbG8=");
        assert_eq!(
            encoded.parts[0].payload_bytes(),
            encoded.parts[0].parts[0].raw
        );
    }

    #[test]
    fn an_unknown_charset_is_an_error_not_a_guess() {
        // v1 `get_content()` raises `LookupError: unknown encoding: unknown-8bit`, and v1's
        // `extract_body` caller has no handler, so the error is the answer.
        let wire = b"Content-Type: text/plain; charset=unknown-8bit\r\n\r\ncaf\xe9";
        assert_eq!(
            extract_body(wire),
            Err(MailError::UnknownCharset("unknown-8bit".to_string()))
        );
        // windows-1252 and latin-1 decode byte-wise, as probed.
        let cp = b"Content-Type: text/plain; charset=windows-1252\r\n\
            Content-Transfer-Encoding: base64\r\n\r\nam9lIHdhc+w=";
        // `am9lIHdhc+w=` is the bytes `joe was\xec`, so this reads as `ì` (probed:
        // `base64` + `windows-1252` gives `joe wasì`). cp1252 and latin-1 agree from
        // 0xA0 up, which is why the cp1252 table only covers 0x80..=0x9F.
        assert_eq!(extract_body(cp).unwrap(), "joe wasì");
        let latin = b"Content-Type: text/plain; charset=iso-8859-1\r\n\r\ncaf\xe9";
        assert_eq!(extract_body(latin).unwrap(), "café");
    }

    /// The `get_filename()` answer for a Content-Disposition header holding `params`.
    fn filename_of(params: &str) -> Option<String> {
        let wire = "Content-Disposition: attachment; ".to_string() + params + "\r\n\r\nx";
        Part::from_wire(wire.as_bytes()).filename()
    }

    /// The same, with a Content-Type in front of it, for the `name` fallback.
    fn filename_with_type(type_params: &str, disposition: &str) -> Option<String> {
        let wire = "Content-Type: application/pdf; ".to_string()
            + type_params
            + "\r\nContent-Disposition: "
            + disposition
            + "\r\n\r\ny";
        Part::from_wire(wire.as_bytes()).filename()
    }

    #[test]
    fn rfc2231_continuation_chunks_follow_the_header_parser() {
        // Probe n: every row is what `policy=email.policy.default` answers for `get_filename()`,
        // probed against CPython 3.11 rather than reasoned out.
        let cases: &[(&str, Option<&str>)] = &[
            // Chunks are ordered by index, not by the wire, and a gap in the indexes is open.
            (
                r"filename*2*=C; filename*0*=UTF-8''A; filename*1*=B",
                Some("ABC"),
            ),
            (r"filename*0*=UTF-8''A; filename*2*=C", Some("AC")),
            // A repeated index keeps both chunks, in wire order — the sort is stable.
            (
                r"filename*0*=UTF-8''A; filename*0*=UTF-8''Z; filename*1*=B",
                Some("AZB"),
            ),
            // Leading zeros do not move a chunk and the index has no upper bound: CPython reads it
            // with an unbounded `int()`, so it is held here as text and ordered as text.
            (r"filename*0*=UTF-8''A; filename*01*=B", Some("AB")),
            (r"filename*99999999999999999999*=A", Some("A")),
            // First entry wins, either shape; a series is one entry at its first chunk and an
            // unrelated parameter sitting between two chunks does not split it.
            (r"filename=x.pdf; filename*0*=UTF-8''B.pdf", Some("x.pdf")),
            (r"filename*0*=UTF-8''B; filename=x.pdf", Some("B")),
            (r"filename*0*=UTF-8''B; other=x; filename*1*=C", Some("BC")),
            // An index that is not plain digits is no chunk at all: it names another parameter.
            (r"filename*0*=UTF-8''B; filename*+1*=C", Some("B")),
            (r"filename*0*=UTF-8''B; filename*1x*=C", Some("B")),
            // Chunk 0 must spell `charset''value`. An empty charset is fine, a language tag is
            // not, and a charset outside the RFC 2231 attrchar set kills the whole chunk.
            (r"filename*0*=''x; filename*1*=y", Some("xy")),
            (r"filename*0*=UTF-8''; filename*1*=C", Some("C")),
            (r"filename*0*=UTF-8'en''B; filename*1*=C", Some("C")),
            (r"filename*0*=B; filename*1*=C", Some("C")),
            (r"filename*0*=*UTF-8''B; filename*1*=C", Some("C")),
            (r"filename*0*=a b''B; filename*1*=C", Some("C")),
            (r"filename*0*=%20''B; filename*1*=C", Some("BC")),
            (r"filename*0*=9''B; filename*1*=C", Some("BC")),
            // No trailing `*` on the chunk names, so nothing is percent-encoded and no charset is
            // expected: both chunks keep their own text.
            (r"filename*0=B; filename*1=C", Some("BC")),
            // A series that starts above chunk 0 declares no charset, so the bytes are read utf-8.
            (r"filename*1*=caf%C3%A9.pdf", Some("café.pdf")),
            (r"filename*1*=caf%E9.pdf", Some("caf\u{FFFD}.pdf")),
            // A declared charset names a codec, or the bytes are read as utf-8 with replacement.
            (r"filename*0*=iso-8859-1''caf%E9.pdf", Some("café.pdf")),
            (r"filename*0*=xyz-9''caf%E9.pdf", Some("caf\u{FFFD}.pdf")),
            (r"filename*0*=xyz-9''caf%C3%A9.pdf", Some("café.pdf")),
            // A quoted chunk is still a chunk.
            (r#"filename*0*="UTF-8''A"; filename*1*="B""#, Some("AB")),
        ];
        for (params, expected) in cases {
            assert_eq!(
                filename_of(params).as_deref(),
                *expected,
                "as sent: {params}"
            );
        }
    }

    #[test]
    fn a_broken_single_form_rfc2231_parameter_leaves_nothing_behind() {
        // Probe n: the parser drops these two whole — the header comes back as plain
        // `attachment;` — so the lookup moves on to the Content-Type `name` parameter.
        assert_eq!(filename_of(r"filename*=UTF-8'B"), None);
        assert_eq!(filename_of(r"filename*=*UTF-8''B.pdf"), None);
        let fallback = filename_with_type("name=f.pdf", r"attachment; filename*=UTF-8'B");
        assert_eq!(fallback.as_deref(), Some("f.pdf"));
        // A `*` suffix whose value holds no `'` at all is an ordinary value (probe n).
        assert_eq!(filename_of(r"filename*=B.pdf").as_deref(), Some("B.pdf"));
    }

    #[test]
    fn a_text_part_with_no_charset_is_read_as_us_ascii() {
        // Probe o: `get_text_content` decodes with `msg.get_charset() or DEFAULT_CHARSET` and
        // `DEFAULT_CHARSET` is `us-ascii`, so a `text/plain` part that names no charset turns the
        // two bytes of an utf-8 `é` into two replacement characters, not into `é`.
        let wire = |charset: &str| {
            let mut head = "Content-Type: text/plain".to_string();
            if !charset.is_empty() {
                head += "; charset=";
                head += charset;
            }
            head + "\r\nContent-Transfer-Encoding: base64\r\n\r\nw6k="
        };
        assert_eq!(
            extract_body(wire("").as_bytes()).unwrap(),
            "\u{FFFD}\u{FFFD}"
        );
        assert_eq!(extract_body(wire("utf-8").as_bytes()).unwrap(), "é");
    }

    #[test]
    fn an_empty_filename_parameter_stops_the_name_fallback() {
        // Probe p: `filename=""` is a value, so `get_filename()` answers `""` and never reads the
        // Content-Type `name`; v1 then takes `attachment_{n}` (`imap_handler.py:181`, `:212`). An
        // absent parameter does fall back.
        assert_eq!(
            filename_with_type("name=x.txt", "attachment; filename=\"\"").as_deref(),
            None
        );
        assert_eq!(
            filename_with_type("name=x.txt", "attachment").as_deref(),
            Some("x.txt")
        );
    }

    #[test]
    fn several_text_parts_join_with_a_single_newline() {
        // v1 `"\n".join(bodies)` in walk order (`imap_handler.py:152-160`).
        let wire = b"Content-Type: multipart/mixed; boundary=Z\r\n\r\n--Z\r\n\
            Content-Type: text/plain\r\n\r\none\r\n--Z\r\nContent-Type: text/plain\r\n\r\ntwo\r\n\
            --Z--";
        assert_eq!(extract_body(wire).unwrap(), "one\ntwo");
    }

    // --- the JSON rows v1 hands the store -----------------------------------------------

    #[test]
    fn parse_headers_answers_v1s_exact_keys() {
        let headers = b"Return-Path: <sender@example.org>\r\n\
            Received: from x by y\r\n\
            Message-ID: <mid-1@example.org>\r\n\
            In-Reply-To: <mid-0@example.org>\r\n\
            Subject: =?utf-8?q?Caf=C3=A9_Morning?=\r\n\
            From: \"Doe, J.\" <joe@example.org>\r\n\
            To: a@example.org, b@example.org\r\n\
            Date: Mon, 06 Jan 2025 12:00:00 +0100\r\n\
            List-Unsubscribe: <https://lists.example.org/unsub>\r\n\r\n";
        assert_eq!(
            parse_headers(15, headers),
            json!({
                "uid": 15,
                "message_id": "<mid-1@example.org>",
                "in_reply_to": "<mid-0@example.org>",
                "subject": "Café Morning",
                "from_name": "Doe, J.",
                "from_addr": "joe@example.org",
                "to": "a@example.org, b@example.org",
                "date": "2025-01-06T12:00:00+01:00",
                "has_unsubscribe": true,
            })
        );
    }

    #[test]
    fn parse_headers_defaults_are_the_empty_strings() {
        let row = parse_headers(3, b"Subject: no headers but a subject\r\n\r\n");
        assert_eq!(row["uid"], json!(3));
        assert_eq!(row["message_id"], json!(""));
        assert_eq!(row["in_reply_to"], json!(""));
        assert_eq!(row["from_name"], json!(""));
        assert_eq!(row["from_addr"], json!(""));
        assert_eq!(row["to"], json!(""));
        assert_eq!(row["date"], json!(""));
        assert_eq!(row["has_unsubscribe"], json!(false));
        // `_hdr` (`imap_handler.py:91-93`) answers `""` for a missing header, never `None`.
        // The key order is v1's dict order, insertion order, because that is what v1 serialises
        // and what a byte-for-byte comparison of a stored row sees.
        let keys: Vec<&str> = row
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            vec![
                "uid",
                "message_id",
                "in_reply_to",
                "subject",
                "from_name",
                "from_addr",
                "to",
                "date",
                "has_unsubscribe",
            ]
        );
    }

    #[test]
    fn an_empty_header_value_is_not_a_null() {
        // v1 `_hdr` is `str(v) if v else ""`, so an empty `In-Reply-To:` answers `""`.
        let row = parse_headers(4, b"In-Reply-To: \r\nSubject: s\r\n\r\n");
        assert_eq!(row["in_reply_to"], json!(""));
        assert_eq!(row["date"], json!(""));
    }

    #[test]
    fn a_duplicated_header_takes_the_first_and_presence_is_case_insensitive() {
        let row = parse_headers(
            5,
            b"Message-ID: <first>\r\nMessage-ID: <second>\r\nlist-unsubscribe: <x>\r\n\r\n",
        );
        assert_eq!(row["message_id"], json!("<first>"));
        assert_eq!(row["has_unsubscribe"], json!(true));
    }

    // --- probe f: the collision rename and the extension fallback ------------------------

    const TWO_ATTACHMENTS: &[u8] = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n\
        --OUT\r\n\
        Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"report.pdf\"\
        \r\nContent-Transfer-Encoding: base64\r\n\r\nUkVQ\r\n\
        --OUT\r\n\
        Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"report.pdf\"\
        \r\nContent-Transfer-Encoding: base64\r\n\r\nTkVX\r\n\
        --OUT\r\n\
        Content-Type: application/zip\r\nContent-Disposition: attachment\r\n\
        Content-Transfer-Encoding: base64\r\n\r\nenp6\r\n\
        --OUT--";

    #[test]
    fn the_collision_counter_splits_at_the_last_dot() {
        let dir = scratch("collide");
        let rows = extract_attachments(TWO_ATTACHMENTS, &dir).unwrap();
        // `report.pdf` twice → `report.pdf`, `report_2.pdf`; the nameless part takes
        // `attachment_2` plus `mime_names::extension_for`'s answer for `application/zip`, which
        // is also CPython's `mimetypes.guess_extension` answer.
        assert_eq!(
            names(&rows),
            vec!["report.pdf", "report_2.pdf", "attachment_2.zip"]
        );
        assert_eq!(rows[0]["size"], json!(3));
        assert_eq!(rows[0]["mime"], json!("application/pdf"));
        assert_eq!(rows[2]["size"], json!(3));
        assert_eq!(rows[2]["mime"], json!("application/zip"));
        assert_eq!(
            rows[0]["path"],
            json!(dir.join("report.pdf").to_string_lossy().to_string())
        );
        assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"REP");
        assert_eq!(std::fs::read(dir.join("report_2.pdf")).unwrap(), b"NEW");
        assert_eq!(std::fs::read(dir.join("attachment_2.zip")).unwrap(), b"zzz");
        let meta = attachment_meta(TWO_ATTACHMENTS);
        assert_eq!(meta.len(), 3);
        assert_eq!(meta[2]["filename"], json!("attachment_2"));
        assert_eq!(meta[2]["size"], json!(3));
        finish(&dir);
    }

    #[test]
    fn a_name_already_on_disk_forces_the_next_candidate() {
        let dir = scratch("existing");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("report.pdf"), b"already there").unwrap();
        let rows = extract_attachments(TWO_ATTACHMENTS, &dir).unwrap();
        assert_eq!(
            names(&rows),
            vec!["report_2.pdf", "report_3.pdf", "attachment_2.zip"]
        );
        assert_eq!(
            std::fs::read(dir.join("report.pdf")).unwrap(),
            b"already there"
        );
        finish(&dir);
    }

    #[test]
    fn a_dotfile_and_a_multi_dot_name_split_like_os_path_splitext() {
        // probe f: `a.tar.gz` splits at the *last* dot, `.gitignore` has no extension.
        assert_eq!(
            splitext("a.tar.gz"),
            ("a.tar".to_string(), ".gz".to_string())
        );
        assert_eq!(
            splitext(".gitignore"),
            (".gitignore".to_string(), String::new())
        );
        assert_eq!(splitext("noext"), ("noext".to_string(), String::new()));
        assert_eq!(splitext("a."), ("a".to_string(), ".".to_string()));
        assert_eq!(splitext(""), (String::new(), String::new()));
        assert_eq!(splitext("..a"), ("..a".to_string(), String::new()));

        let wire = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n--OUT\r\n\
            Content-Type: application/pdf\r\nContent-Disposition: attachment;\r\n\
            \x20filename=\"backup.tar.gz\"\r\nContent-Transfer-Encoding: base64\r\n\r\nMQ==\r\n\
            --OUT\r\n\
            Content-Type: application/pdf\r\nContent-Disposition: attachment;\r\n\
            \x20filename=\"backup.tar.gz\"\r\nContent-Transfer-Encoding: base64\r\n\r\nMg==\r\n\
            --OUT--";
        let dir = scratch("multidot");
        let rows = extract_attachments(wire, &dir).unwrap();
        // The folded parameter is one value, and the counter goes on the *last* dot.
        assert_eq!(names(&rows), vec!["backup.tar.gz", "backup.tar_2.gz"]);
        finish(&dir);
    }

    #[test]
    fn an_unsafe_name_is_sanitised_before_it_is_written() {
        let wire = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n--OUT\r\n\
            Content-Type: text/plain\r\nContent-Disposition: attachment; filename=\"../../etc/passwd\"\r\n\r\nsecret\r\n\
            --OUT\r\n\
            Content-Type: text/plain\r\nContent-Disposition: attachment; filename=\"caf\xc3\xa9 r\xc3\xa9sum\xc3\xa9.txt\"\r\n\r\nhi\r\n\
            --OUT--";
        let dir = scratch("unsafe");
        let rows = extract_attachments(wire, &dir).unwrap();
        assert_eq!(names(&rows), vec!["etc_passwd", "cafe_resume.txt"]);
        assert!(dir.join("etc_passwd").is_file());
        assert_eq!(std::fs::read(dir.join("cafe_resume.txt")).unwrap(), b"hi");
        // Nothing escaped the directory.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        finish(&dir);
    }

    #[test]
    fn the_destination_directory_is_created_when_it_is_missing() {
        let root = scratch("missing");
        let dir = root.join("deep").join("down");
        let rows = extract_attachments(TWO_ATTACHMENTS, &dir).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(dir.is_dir());
        finish(&root);
    }

    #[test]
    fn a_single_part_message_can_be_an_attachment() {
        // v1 `parts = list(msg.walk()) if msg.is_multipart() else [msg]` (`imap_handler.py:195`).
        let wire = b"Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"solo.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nU29sbw==\r\n";
        let dir = scratch("solo");
        let rows = extract_attachments(wire, &dir).unwrap();
        assert_eq!(rows[0]["filename"], json!("solo.pdf"));
        assert_eq!(std::fs::read(dir.join("solo.pdf")).unwrap(), b"Solo");
        finish(&dir);
    }

    // --- probe g: `safe_filename` --------------------------------------------------------

    #[test]
    fn safe_filename_matches_werkzeug_on_the_probed_shapes() {
        let cases = [
            ("Café report.pdf", "Cafe_report.pdf"),
            ("../../etc/passwd", "etc_passwd"),
            ("..", ""),
            ("", ""),
            ("....", ""),
            ("日本語.pdf", "pdf"),
            ("!@#$.pdf", "pdf"),
            ("  spaces  ", "spaces"),
            ("a\tb", "a_b"),
            ("--x--", "--x--"),
            ("con", "con"),
            ("CON", "CON"),
            ("straße.pdf", "strae.pdf"),
            ("Øre.pdf", "re.pdf"),
            ("file\u{200B}.pdf", "file.pdf"),
            ("a\\b.pdf", "ab.pdf"),
            ("a / b", "a_b"),
            ("C:\\x\\y.pdf", "Cxy.pdf"),
            ("x//y", "x_y"),
            ("report final.PDF", "report_final.PDF"),
            ("...py", "py"),
            (".pdf", "pdf"),
            ("_x_", "x"),
            ("-x-", "-x-"),
            ("file.tar.gz", "file.tar.gz"),
        ];
        for (name, want) in cases {
            assert_eq!(safe_filename(name), want, "for {name:?}");
        }
    }

    #[test]
    fn the_cap_is_255_characters_and_a_pathological_extension_is_dropped() {
        // `filename_utils.py:26-33`: keep the extension inside the cap, and drop an extension
        // that is itself as long as the cap so the slice cannot go negative.
        let long = format!("{}.pdf", "a".repeat(300));
        let kept = safe_filename(&long);
        assert_eq!(kept, format!("{}{}", "a".repeat(251), ".pdf"));
        assert_eq!(kept.chars().count(), 255);
        let bad = format!("x.{}", "e".repeat(300));
        assert_eq!(safe_filename(&bad), format!("x.{}", "e".repeat(253)));
    }

    #[test]
    fn an_all_dot_name_is_empty_and_the_fallback_names_the_file() {
        // `safe_filename("..")` is `""` exactly as werkzeug answers it; v1's caller then uses
        // `attachment_{n}` plus the extension (`imap_handler.py:203-208`), which is the only
        // thing standing between such a part and an unusable name on disk.
        assert_eq!(safe_filename(".."), "");
        let wire = b"Content-Type: multipart/mixed; boundary=OUT\r\n\r\n--OUT\r\n\
            Content-Type: text/plain\r\nContent-Disposition: attachment; filename=\"..\"\r\n\r\ndots\r\n\
            --OUT--";
        let dir = scratch("dots");
        let rows = extract_attachments(wire, &dir).unwrap();
        assert_eq!(rows[0]["filename"], json!("attachment_0.txt"));
        assert_eq!(
            std::fs::read(dir.join("attachment_0.txt")).unwrap(),
            b"dots"
        );
        finish(&dir);
    }

    #[test]
    fn secure_filename_never_keeps_a_separator_or_a_leading_dot_or_underscore() {
        for name in [
            "../x", "..\\x", "./././y", "...", "_x_", "  ", ".", "a.", ".a",
        ] {
            let out = secure_filename(name);
            assert!(!out.contains('/') && !out.contains('\\'), "for {name:?}");
            assert!(
                !out.starts_with('.') && !out.starts_with('_'),
                "for {name:?}"
            );
            assert!(
                out.chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')),
                "for {name:?}"
            );
        }
    }

    #[test]
    fn an_empty_message_yields_the_default_row_and_no_parts() {
        assert_eq!(extract_body(b"").unwrap(), "");
        assert!(attachment_meta(b"").is_empty());
        let dir = scratch("empty");
        assert!(extract_attachments(b"", &dir).unwrap().is_empty());
        finish(&dir);
        assert_eq!(parse_headers(0, b"")["subject"], json!(""));
        assert_eq!(parse_headers(0, b"")["date"], json!(""));
    }
}
