//! CalDAV: the [`CalendarStore`] adapter v1's `CaldavHandler` becomes.
//!
//! v1 source: `backend/capabilities/mail_capability/caldav_handler.py`, 745 lines, read in
//! full for this port. Provenance is cited as `file:line` and lives here rather than in
//! `plan/v1-map-*.md` because almost every rule below is a *wire* rule the oracle measured, so
//! the citation and the measurement belong together.
//!
//! The oracle is the live Python install, not v1's declared floors:
//! `/Users/dylangrech/.chalie/venv/bin/python` = **3.11.14**, **caldav 3.7.0**,
//! **requests 2.34.2**, **icalendar 7.3.0**, **lxml 6.1.3**, **vobject 0.9.9**. v1 only floors
//! them — `backend/pyproject.toml:55` `caldav>=1.3.0`, `:56` `icalendar>=5.0.0`, `:58`
//! `vobject>=0.9.7` — and never pins, so what the user's product does today is what 3.7.0 does.
//! Library call sites are cited `lib:<file>:<line>` from that same install.
//!
//! ## The map
//!
//! | seam method | v1 | requests v1 pays (two calendars, P1–P18) |
//! |---|---|---|
//! | `create(&EventDraft)` | `create_event` `:304-382` | 3 PROPFIND + 1 PUT = **4** |
//! | `update(uid, updates)` | `update_event` `:439-463` + `_apply_event_updates` `:407-437` | 3 + 3 REPORT + 1 PUT = **7** |
//! | `delete(uid)` | `delete_event` `:465-487` | 3 + 3 REPORT + 1 DELETE = **7** |
//! | `list(start, end)` | `list_events` `:493-512` + `_collect_events` `:606-623` | 3 + 1 REPORT per calendar = **5** |
//! | `get(uid, title)` | `get_event` `:514-540`, `_find_parsed_by_uid` `:625-639`, `_events_matching_title` `:641-656` | uid hit **6**, uid miss **9**, title **5**, neither **0** |
//! | `free_slots(start, end)` | `find_free_slots` `:741-742` | **0** |
//! | `attendees(uid)` | `get_attendees` `:744-745` | **0** |
//!
//! Discovery is the first three PROPFINDs of every row: `PROPFIND Depth 0` on the base URL for
//! `{DAV:}current-user-principal`, `PROPFIND Depth 0` on that principal for
//! `{urn:ietf:params:xml:ns:caldav}calendar-home-set`, `PROPFIND Depth 1` on the home for the
//! children. v1 pays it per operation because it builds a client per call
//! (`capability.py:483` `_open_caldav_client`, run by `:643` `_run_caldav`), and this adapter
//! keeps that behaviour rather than caching a principal that could outlive a `calendar=` change.
//!
//! ## Probes
//!
//! v1's own `CaldavHandler` driven against an in-process fake DAV server that records every
//! request byte-for-byte: `/private/tmp/caldav-probes/fake_server.py`, transcripts in
//! `/private/tmp/caldav-probes/oracle*.txt`, interpreter as above. The clock was frozen at
//! `2026-12-11T20:15:32Z` so bodies are reproducible. What each probe settled:
//!
//! - **P0** The versions in the header above.
//! - **P1/P2** `create_event`: 4 requests, ending in `PUT <collection>/<uuid4>.ics` with
//!   `Content-Type: text/calendar; charset="utf-8"` and **no** conditional header. A `calendar`
//!   preference that matches nothing falls back to the first calendar (P2 PUTs to `work/`) —
//!   `next((c for c in calendars if c.name == cal_pref), calendars[0])`, `:320-321`.
//! - **P3** `list_events` with no params: 5 requests, one `REPORT Depth 1 calendar-query` per
//!   calendar, in listing order, and **no GETs** — the reply carries `calendar-data` inline.
//!   Query props are `calendar-data` + `getetag` + `schedule-tag` (`dav::CALENDAR_QUERY_PROPS`),
//!   not the `calendar-color` a reader might expect.
//! - **P3/P4/P5/P6** The window. `_resolve_window` (`:547-595`) hands the server its window
//!   widened by `_TIME_RANGE_MARGIN = timedelta(days=1)` at **both** ends (`lib:search.py:41`):
//!   no params → `[now, now+7d]` → `start="20261210T201532Z" end="20261219T201532Z"`; explicit
//!   `2026-01-01`→`2026-02-02` → `start="20251231T000000Z" end="20260203T000000Z"`. The `_7` is
//!   `_LIST_DEFAULT_FUTURE_DAYS` (`:29`), not the 30 of `_DEFAULT_PAST_DAYS`/`_DEFAULT_FUTURE_DAYS`.
//!   `date_to` landing on midnight — in UTC, or in the user's telemetry zone (`:556-570`) — buys
//!   one extra day so a bare date covers its whole day; the response shapes confirm the bump, and
//!   the local-zone test sits inside v1's own `except: pass` so an unresolvable zone name simply
//!   skips the second test. An inverted window is **swapped**, not rejected (`:589-591`, P6).
//! - **P7/P8** `get_event` by uid: 6 requests on a hit, 9 on a miss. The 3 REPORTs per calendar
//!   are the library fanning one UID filter out over `VEVENT`, `VTODO`, `VJOURNAL`
//!   (`lib:search.py:225-227`), VEVENT first, each body a bare
//!   `<c:comp-filter name="VEVENT"><c:prop-filter name="UID"><c:text-match collation="i;octet">`
//!   with **no** `time-range`. `i;octet` because `_collation_str` falls through to it for a UID
//!   (`lib:search.py:52-60`) — case-sensitive, so a lowercase uid never matches a stored
//!   uppercase one, which is a behaviour, not an attribute value.
//! - **P9** `get_event` by title: 5 requests, window `[now-30d, now+365d]` widened by the same
//!   margin (`:649-651`), matched client-side as a case-insensitive **substring** of `summary`
//!   (`:653-656`), then collapsed to one occurrence per uid by `_representative_per_uid`.
//! - **P10** Neither uid nor title: `{"error": "Parameter 'uid' or 'title' is required."}`, 0
//!   requests. Same string from `_resolve_write_uid` (`:664`, P14/P17).
//! - **P11** `_representative_per_uid` (`:678-708`) keeps, per uid, the soonest occurrence at or
//!   after `now`, else the latest one; uid-less events pass through untouched and, because v1
//!   appends them inside the first loop, they come **before** every representative in the output.
//! - **P12/P13** `update_event`: 7 requests; the PUT goes to the object's own href **guarded**
//!   (`If-Match: "etag-b.ics"`, or `If-Schedule-Tag-Match` when the server answered a
//!   Schedule-Tag — `dav::put_if_unchanged` encodes that precedence, `lib:calendarobjectresource.py:1317-1325`).
//!   The body is the fetched blob re-emitted: untouched properties keep their raw value *and*
//!   their parameters (P13 shows `DTSTART;TZID=Europe/Malta:20260116T070000` surviving an edit
//!   that never touched it), `DTSTAMP` is not rewritten, and the VEVENT keys come out in
//!   icalendar's canonical order with the leftovers alphabetical: `SUMMARY, DTSTART, DTEND,
//!   DURATION, DTSTAMP, UID, RECURRENCE-ID, SEQUENCE, RRULE, RDATE, EXDATE`, then e.g.
//!   `DESCRIPTION`, `LOCATION` (`lib:caselessdict.py:288`, `lib:component.py canonical_order`).
//!   The VCALENDAR keeps its own `PRODID` (`-//x//EN` in the fixture) — only `create_event`
//!   writes `-//CaldavHandler//EN` (`:338`). An update sets a key only when the seam's map
//!   carries it: `summary`/`dtstart`/`dtend` need presence **and** non-null, `location`,
//!   `description` and `recurrence` need presence alone, and a present-but-falsy one **removes**
//!   the property (P13 drops `RRULE` and `LOCATION` that way, `:407-437`). Only the first VEVENT
//!   of the blob is touched; the rest is echoed (`break`, `:437`). Returns `{"uid": uid, "updated": true}`.
//! - **P16** `delete_event`: same three fan-out REPORTs, then `DELETE` the hit's href with no
//!   conditional. `{"uid": uid, "deleted": true}`. A miss is
//!   `{"error": "Event not found (UID: <uid>)"}`, the same string `update_event` returns (`:452`, `:486`).
//! - **P18** `find_free_slots`/`get_attendees`: 0 requests, `{"error": "This calendar operation
//!   is not currently supported."}` — v1's own bodies (`:741-745`), not a port's shortcut.
//! - **P19** `create_event` validation, verbatim: `"Parameter 'summary' is required."`,
//!   `"Parameter 'dtstart' is required (ISO 8601 UTC)."`, `"Parameter 'dtend' is required (ISO
//!   8601 UTC)."`, and `vRecur.from_ical` failing → `"Invalid recurrence rule 'FREQ=BOLLOCKS':
//!   Expected frequency, got: BOLLOCKS"`. An *unparseable but present* `dtstart` is not a
//!   validation failure: `time_utils.parse_utc` returns its `datetime.min` sentinel and v1 PUTs
//!   `DTSTART:00010101T000000Z`, then reports `"dtstart": "0001-01-01T00:00:00+00:00"`.
//! - **P21** What the server stored after a create with commas, semicolons, backslashes and
//!   quotes in `SUMMARY`: `SUMMARY:a\,b\;c\\d` with the quotes literal and the line folded at 75
//!   octets (continuation lines start with one space, the folded main line was 78 octets of the
//!   value with CRLF). `DESCRIPTION:line1\nline2` came out as the two-character escape `\N`.
//!   `"` and `\q` are left alone — this is `lines`/`vevent`'s escaping law, written back here.
//! - **P22** A dead server: the discovery PROPFIND raises out of v1's `except Exception as exc`
//!   and the caller sees `{"error": str(exc)}`, e.g.
//!   `"HTTPConnectionPool(host='127.0.0.1', port=60070): Read timed out. (read timeout=10)"`.
//!   This layer therefore returns `{"error": <Display of the wire error>}` and never a panic.
//! - **S1/S2/S3** (`oracle7.txt`, `oracle8.txt`, `oracle9b.txt`) `expand=True` is client-side:
//!   the server answers with the master and `date_search` materialises the occurrences that
//!   intersect the window, each occurrence with `recurrence: null` (S2: `recurrence values
//!   present: ['None']`), the set bounded by the window rather than by a count (UNBOUNDED weekly
//!   → 5 rows inside a 30-day window). The UID search of `get_event` does **not** expand, so a
//!   recurring event read by uid keeps `recurrence: "FREQ=DAILY;COUNT=4"` and one row (T1).
//!   `list_events` then sorts soonest-first and keeps the **head** (`events[:limit]`, `:503-504`)
//!   — the earliest `limit`, which is the opposite of the newest-N truncation that has bitten
//!   this repo twice, and correct here only because the sort is ascending. `limit` comes from
//!   `_resolve_limit` (`:598-604`: default 50, clamped to `max(1, min(limit, 200))`) and the
//!   frozen seam carries no limit argument, so this adapter uses the default.
//!
//! ## Reuse, and the hand-rolled remainder
//!
//! Nothing here speaks HTTP, builds DAV XML by hand, or reads an ICS property: `dav::DavWire`
//! (`principal_url`, `calendar_home`, `propfind`, `report`, `get`, `put`, `put_if_unchanged`,
//! `delete`) plus `dav::calendar_query`, `dav::join_url` and `vevent::parse_event` are the whole
//! toolset, and `services::locale` is the whole clock. Ledger rule 22, so the remainder is
//! named item by item:
//!
//! 1. `write_event` — there is no ICS *writer* anywhere in the tree. `lines` and `vevent` read
//!    (`unfold`, `text_value`, `parse_event`) and nothing emits, so the create envelope and the
//!    update re-emission (canonical order, escaping, 75-octet folding, CRLF) are here, pinned by
//!    P12/P13/P21. Hoisting them into `vevent.rs` as the counterpart of `parse_event` is the
//!    obvious next move and is listed under "asks" below.
//! 2. `expand_events` — the occurrence generator `icalendar` gets from `dateutil.rrule`. No
//!    crate in `Cargo.lock` (404 entries, pinned) generates recurrences, so it is civil date
//!    arithmetic over the same `laravel::time` API `vevent` uses.
//! 3. `py_repr` — three of v1's error strings interpolate a Python `repr()` of a user string
//!    (`:666`, `:670`, `:718`), which is a quoting rule, not a Rust `Debug` (`Debug` escapes
//!    `"` and prints `\u{…}` for a non-printable ASCII that Python writes bare).
//!
//! ## Divergences, and the asks for closed files
//!
//! - **The uid fan-out is sent once, not three times** (P7: 6 requests → 3; P8: 9 → 5). The two
//!   extra REPORTs differ only in the `comp-filter` name and their results are dropped by v1's
//!   own VEVENT-only parse, so the answer is unchanged and the user pays four fewer round trips
//!   per lookup. Restoring them is a loop over `["VEVENT", "VTODO", "VJOURNAL"]` plus a component
//!   argument on `dav::calendar_query` (which today hard-codes `VEVENT`) — say the word.
//! - **The home PROPFIND asks three properties, not five.** `dav::CALENDAR_LIST_PROPS` adds
//!   `calendar-color` and `getctag`, which v1 asks only on the `sync` path it never takes; this
//!   file passes its own `HOME_PROPS` to `DavWire::propfind` so the wire matches P3 byte-for-byte
//!   apart from the `c:`/`d:` namespace prefixes `dav` has always used. If you would rather the
//!   constant carry one list, `CALENDAR_LIST_PROPS` shrinking to these three is the exact patch.
//! - **Namespace prefixes**: v1's XML declares `xmlns:D="DAV:"`/`xmlns:C="urn:…"` and writes
//!   `<C:calendar-query>`; `dav::propfind_body`/`dav::calendar_query` write `d:`/`c:`. Prefix
//!   choice is not semantics (RFC 4918 §11.1) and every server in the transcript accepted the
//!   `d:` form; the ask, if you want byte-identity, is one constant in `dav.rs`.
//! - **`sync-collection` is not ported because v1 never sends it.** All seven call sites go
//!   through `principal.calendars()` + `date_search()`/`search(uid=)`, so `sync=True` and its
//!   `400`-retry-with-no-token leg (`calendarobjectresource.py:1509` and its no-retry guard at `:1546-1560`) cost v1 zero requests
//!   (P3, P7, P12, P16 transcripts). The fallback the brief warns about is the *other* direction:
//!   a server that omits `calendar-data` from a query reply makes v1 GET each hit, and this
//!   adapter reproduces that cost rather than hiding it (`each_hit`).
//! - **Error text is the transport's own.** `{"error": str(exc)}` at v1's layer becomes
//!   `{"error": DavError::Display}` here; the session layer keeps the same end state (`ports.rs`),
//!   and Python's exception strings (`HTTPConnectionPool(...)`) are not reproducible and were
//!   never promised — the shape and the failure mode are.
//! - **`Invalid recurrence rule` loses icalendar's tail.** P19e's message ends with
//!   `Expected frequency, got: BOLLOCKS`, which is `vRecur`'s parser text. Reproducing it means
//!   porting icalendar's error vocabulary; this port keeps v1's prefix and quotes the rule.
//! - **An empty calendar list**: `create_event` tests the list at `:331-332` and answers
//!   `"No calendars found on the CalDAV server."` there, so the `calendars[0]` default at `:336`
//!   never raises; `list` answers an empty page and `update`/`delete` report the uid as not found
//!   (`:451-452`, `:484`). All four are preserved.
//! - **`name` vs `display_name`**: v1 reads the deprecated `Calendar.name`, which is
//!   `get_display_name()` — a calendar with no `displayname` reads as `None`, so a `calendar`
//!   preference of `"Unknown"` matches nothing in v1 and the first calendar here. Cosmetic only.
//!
//! ## Timezones (D17)
//!
//! The DB stores UTC; the *caller* renders in the telemetry zone through `services::locale`.
//! This seam sits under that and returns exactly what v1 returned: instants formatted by
//! `datetime.isoformat()` on an aware UTC value (`vevent::ISO_UTC`, same as `vevent`'s own
//! `to_value`), and `YYYYMMDDTHHMMSSZ` on the wire, because a CalDAV `time-range` is UTC by RFC
//! 4791 §9.9. So `tz::TimeZone::UTC` appears here only in wire and machine-readable strings,
//! never in prose shown to a human. The one place the user's zone changes the *result* is the
//! midnight test of the window (`whole_day`), which reads `locale::shared_locale().timezone()`
//! exactly as v1 reads `get_timezone_name()` — and where v1's `ZoneInfo` would raise on an
//! unknown name and skip the test, `locale`'s fallback zone *is* UTC, so the test collapses to
//! the UTC one it already failed. Same answer, no exception to catch.
//!
//! Naive and all-day values, unknown `TZID`s and broken `DTSTART`s are `vevent`'s settled rules
//! (unknown TZID reads as floating → UTC, an 8-digit value is all-day, one bad `DTSTART` loses
//! one event); this file neither re-derives nor overrides them. Escaping and folding are the
//! same law `lines` reads with, so what this file writes its reader can read back (P21 round
//! trip).

use std::sync::Arc;
use std::time::Duration;

use laravel::time::{Timestamp, ToSpan, civil, tz};
use serde_json::{Map, Value};

use super::dav::{
    CALENDAR_LIST_PROPS, CALENDAR_QUERY_PROPS, DavError, DavWire, ICS_TYPE, calendar_query,
    join_url,
};
use super::lines::{
    Component, LineError, Property, Stream, parse_property, read_calendar_stream, unfold,
};
// `FREQUENCIES` is the seven `FREQ` values `vFrequency` accepts, imported from `vevent`'s one
// table (`vevent.rs:79-81`) rather than restated here, so the rule the create path rejects in
// `typed_rule` cannot drift from the rule the read path canonicalises.
use super::vevent::{FREQUENCIES, VEvent, parse_event};
use crate::capabilities::ports::{CalendarStore, EventDraft, HttpFetch};
use crate::services::locale;

/// v1 `_CONNECT_TIMEOUT` (`caldav_handler.py:104`), handed to the client at `:155`: the deadline
/// every request on this wire carries. v1's own refusal proves the number — its captured error
/// text reads `Read timed out. (read timeout=10)`. `carddav.rs:385` uses the same 10 s for the
/// sibling wire. The connect half (`capability.py:490`) is the transport's business: `HttpRequest`
/// carries one deadline and `HttpFetch` decides how to spend it.
const READ_TIMEOUT: u64 = 10;

/// v1 `_LIST_DEFAULT_FUTURE_DAYS` (`:29`) — the default window, and the fallback when only one
/// bound parses.
const LIST_WINDOW_DAYS: i64 = 7;

/// v1 `_TITLE_MATCH_PAST_DAYS` / `_TITLE_MATCH_FUTURE_DAYS` (`:31-32`).
const TITLE_PAST_DAYS: i64 = 30;
const TITLE_FUTURE_DAYS: i64 = 365;

/// `lib:search.py:41` `_TIME_RANGE_MARGIN` — applied to both ends of every query window.
const RANGE_MARGIN_DAYS: i64 = 1;

/// v1 `_LIST_DEFAULT_LIMIT` (`:33`). The seam passes no `limit`, so `_resolve_limit`'s
/// `int(None)` would raise and land on this default (`:598-604`).
const LIST_LIMIT: usize = 50;

/// v1 `_ambiguous_title_error` names ten candidates and counts all of them (`:716-721`).
const AMBIGUOUS_SHOWN: usize = 10;

/// v1 `getattr(calendar, "name", None) or "Unknown"` (`:609`).
const UNKNOWN_CALENDAR: &str = "Unknown";

/// The resourcetype that makes a collection a calendar, as `DavEntry::is_type` wants it.
const CALENDAR_TYPE: &str = "{urn:ietf:params:xml:ns:caldav}calendar";

/// `{urn:ietf:params:xml:ns:caldav}schedule-tag`, which `CALENDAR_QUERY_PROPS` asks for and
/// `DavWire::put_if_unchanged` prefers over the etag when guarding an update.
const SCHEDULE_TAG: &str = "{urn:ietf:params:xml:ns:caldav}schedule-tag";

/// v1 `_ERR_OP_UNSUPPORTED`, verbatim (`:741`, `:744`).
const ERR_UNSUPPORTED: &str = "This calendar operation is not currently supported.";

/// v1 `get_event`/`update_event`/`delete_event` when the uid matches nothing (`:533`, `:452`,
/// `:486`), and `_resolve_write_uid`/`get_event` when the caller named nothing (`:525`, `:664`).
const ERR_NO_TARGET: &str = "Parameter 'uid' or 'title' is required.";

/// The answer when the operating system refuses to hand out entropy, worded as `vault.rs:125`
/// words the same condition. v1 has no such sentence because `uuid.uuid4()` at `:339` would raise
/// and land in the `except Exception as exc: return {"error": str(exc)}` at `:380-382`; this port
/// reaches the same end state with its own text rather than a clock-derived imposter.
const ERR_NO_RANDOM: &str = "the system random source is unavailable";

/// The `PRODID` v1's `create_event` adds to the envelope (`:338`). An update echoes the fetched
/// blob's own `PRODID` instead, so this string never reaches the update path.
const PRODID: &str = "-//CaldavHandler//EN";

/// `YYYYMMDDTHHMMSSZ` — icalendar's UTC instant form, on the wire and in a PUT body (P12, P19).
const WIRE_STAMP: &str = "%Y%m%dT%H%M%SZ";

/// Python's `datetime.isoformat()` on an aware UTC value — `vevent`'s `ISO_UTC` (`vevent.rs:87`),
/// needed again for the `window` strings v1's `list_events` returns (`:511-512`).
const ISO_UTC: &str = "%Y-%m-%dT%H:%M:%S%.f%:z";

/// v1's `{"error": str(exc)}` end state (`capability.py:643-660`).
fn err(message: &str) -> Value {
    let mut out = Map::new();
    out.insert("error".to_string(), Value::String(message.to_string()));
    Value::Object(out)
}

/// A wire failure rendered the way v1 renders a raised one: the error's own text, no prefix.
fn wire_err(error: DavError) -> Value {
    err(&error.to_string())
}

/// One entry of v1's event map, already serialized: `vevent` owns the nine keys, this file only
/// ever needs them whole.
fn event_value(event: &VEvent) -> Value {
    event.to_value()
}

/// v1 `_serialize_event` (`:725-731`) on an instant: `isoformat()` of an aware UTC value.
fn iso_utc(at: Timestamp) -> String {
    at.strftime(ISO_UTC).to_string()
}

/// The same instant in the form a `time-range` attribute or an ICS date-time value takes (P3).
fn stamp(at: Timestamp) -> String {
    at.strftime(WIRE_STAMP).to_string()
}

/// Whole-day arithmetic on an instant, the way v1's `timedelta(days=…)` does it: absolute, so a
/// day across a DST change is still 24 hours (`services/locale.rs` probe 8 says the same of v1).
fn shifted(at: Timestamp, days: i64) -> Timestamp {
    at.checked_add(days.days()).unwrap_or(at)
}

/// Python's `repr()` of a `str`, which is what `{title!r}` puts in three of v1's error strings.
/// Single quotes unless the value holds a `'` and no `"`, backslashes and the three control
/// characters Python escapes are doubled, and every other non-printable ASCII is `\xNN`. Values
/// with characters outside the printable range are passed through, where Python would write
/// `\uNNNN` — a difference visible only in an error string naming such an event title.
fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            found if found == quote => {
                out.push('\\');
                out.push(found);
            }
            other if (other < '\u{20}' || other == '\u{7f}') => {
                out.push_str(&format!("\\x{:02x}", other as u32));
            }
            other => out.push(other),
        }
    }
    out.push(quote);
    out
}

/// v1 `_resolve_window`'s midnight test (`:556-570`), both halves. v1 reads `hour`, `minute` and
/// `second` only, so a value at midnight with microseconds still counts as a bare date and buys
/// the extra day — reproduced here rather than tidied up.
fn whole_day(at: Timestamp) -> bool {
    let zone = locale::shared_locale().timezone();
    let utc = at.to_zoned_datetime(tz::TimeZone::UTC).time();
    let local = at.to_zoned_datetime(zone.zone).time();
    midnight(utc) || midnight(local)
}

fn midnight(clock: civil::Time) -> bool {
    clock.hour() == 0 && clock.minute() == 0 && clock.second() == 0
}

/// v1 `_resolve_window` (`:547-595`): two `time_utils.parse_utc` reads, the midnight extension,
/// the 7-day fallback, and the swap that keeps the window usable.
///
/// `parse_utc` never raises — a value it cannot read becomes `datetime.min` (year 1), which is
/// why P19d PUTs `DTSTART:00010101T000000Z` instead of returning an error, and why a garbage
/// `date_to` here widens the window rather than failing the call. Both bounds are read as UTC or
/// converted to it, never as the user's wall clock: the local-zone work v1 does happens upstream
/// in `CalendarAbility`, before the strings reach this function.
fn window(from: &str, to: &str) -> (Timestamp, Timestamp) {
    let now = locale::utc_now();
    let from = from.trim();
    let to = to.trim();
    let start = if from.is_empty() {
        now
    } else {
        locale::parse_utc(from)
    };
    let mut end = now.checked_add(LIST_WINDOW_DAYS.days()).unwrap_or(now);
    if !to.is_empty() {
        let at = locale::parse_utc(to);
        end = if whole_day(at) { shifted(at, 1) } else { at };
    } else if !from.is_empty() {
        end = shifted(start, LIST_WINDOW_DAYS);
    }
    if end < start {
        (end, start)
    } else {
        (start, end)
    }
}

/// One calendar the user owns, in the shape v1's `principal.calendars()` yields: the name v1
/// reads for the `calendar_name` field and the preference match, and the URL every later request
/// is rooted at.
struct Store {
    name: String,
    url: String,
}

/// The object a uid query hit — v1's `CalendarObjectResource`, reduced to what its three callers
/// use: the blob to parse, the href to delete or re-PUT, and the two tags that guard the write.
struct Found {
    href: String,
    raw: String,
    etag: Option<String>,
    schedule_tag: Option<String>,
}

/// The production CalDAV store: a server URL, a calendar preference, and the injected HTTP seam.
///
/// No principal, home, collection list, sync token or object is cached between calls, because v1
/// rebuilds its client per call (`capability.py:483`) and the three discovery PROPFINDs are what
/// makes a `calendar=` change take effect on the very next operation. Caching them would save
/// three requests and quietly retarget the user's writes.
pub struct Caldav {
    wire: DavWire,
    base: String,
    calendar: String,
}

impl Caldav {
    #[must_use]
    pub fn new(base_url: String, calendar: String, http: Arc<dyn HttpFetch>) -> Self {
        Self {
            wire: DavWire::new(http, Duration::from_secs(READ_TIMEOUT)),
            base: base_url,
            calendar,
        }
    }

    /// The three PROPFINDs at the head of every v1 transcript (P1, P3, P7, P12), in the order
    /// v1 pays them: root → principal → home children.
    ///
    /// A failure here is the one failure that reaches the caller as an error, because in v1 it
    /// raises out of `_collect_events` (whose `try` starts *inside* the calendar loop, `:611`)
    /// and lands in `{"error": str(exc)}` (P22).
    fn stores(&self) -> Result<Vec<Store>, Value> {
        let principal = self.wire.principal_url(&self.base).map_err(wire_err)?;
        let home = self.wire.calendar_home(&principal).map_err(wire_err)?;
        let mut stores: Vec<Store> = Vec::new();
        for entry in self
            .wire
            .propfind(&home, 1, &CALENDAR_LIST_PROPS)
            .map_err(wire_err)?
        {
            if !entry.is_type(CALENDAR_TYPE) {
                continue;
            }
            let url = join_url(&home, &entry.href).map_err(wire_err)?;
            stores.push(Store {
                name: entry
                    .display_name()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(UNKNOWN_CALENDAR)
                    .to_string(),
                url,
            });
        }
        Ok(stores)
    }

    /// v1 `create_event`'s target choice (`:334-337`): the preference wins on an exact name match,
    /// otherwise the first calendar in listing order does. The `calendars[0]` at `:336` is never
    /// reached by an empty list, because `:331-332` answers v1's own sentence first — this is the
    /// only write error of the three that is not an "event not found" one.
    ///
    /// `preferred` is the draft's `calendar` when it carries one and the account's otherwise, which
    /// is what v1's `cal_pref = params.get("calendar_name") or ""` (`:326`) reduces to at this
    /// layer. An empty preference matches nothing, because a calendar with no `displayname` reads
    /// as `None` for v1's `getattr(c, "name", "")` and `None == ""` is false.
    fn target<'a>(&self, stores: &'a [Store], preferred: &str) -> Result<&'a Store, Value> {
        stores
            .iter()
            .find(|store| !preferred.is_empty() && store.name == preferred)
            .or_else(|| stores.first())
            .ok_or_else(|| err("No calendars found on the CalDAV server."))
    }

    /// v1 `_collect_events` (`:606-623`): one `calendar-query` at `Depth 1` per calendar, in
    /// listing order, the window widened by `RANGE_MARGIN_DAYS` at both ends (P3–P6), and the
    /// objects read straight out of the reply because the query asks for `calendar-data`.
    ///
    /// v1's two `except` blocks decide what a failure costs and both are silent at this layer:
    /// a calendar whose REPORT fails loses that calendar (`logger.exception`, `:622-623`) and a
    /// blob that will not parse loses that blob (`logger.warning`, `:618-621`). Nothing is logged
    /// because nothing in `capabilities/mail` logs; the caller sees fewer events and no error,
    /// exactly as v1's caller does.
    fn collect(&self, stores: &[Store], start: Timestamp, end: Timestamp) -> Vec<VEvent> {
        let from = stamp(shifted(start, -RANGE_MARGIN_DAYS));
        let to = stamp(shifted(end, RANGE_MARGIN_DAYS));
        let Ok(body) = calendar_query(Some((&from, &to)), None, &CALENDAR_QUERY_PROPS) else {
            return Vec::new();
        };
        let mut events: Vec<VEvent> = Vec::new();
        for store in stores {
            let Ok(entries) = self.wire.report(&store.url, &body) else {
                continue;
            };
            for entry in &entries {
                let Some(raw) = entry.data() else { continue };
                if let Ok(parsed) = parse_event(raw, &store.name) {
                    events.extend(parsed);
                }
            }
        }
        events
    }

    /// v1's two uid walkers — `_find_event_by_uid` (`:384-393`) for the write paths and
    /// `_find_parsed_by_uid` (`:625-639`) for `get_event` — share one search: ask each calendar in
    /// listing order for the uid, hand the first object of any answer to `accept`, and stop the
    /// moment it takes it. v1 pays three REPORTs per calendar here (P7, P8) for the reason in the
    /// module doc; this port pays one.
    ///
    /// The walk is lazy on purpose because the request count depends on it: a uid that lives in the
    /// first calendar costs v1 three REPORTs and never touches the second one (P7 = 6, P12 = 7).
    /// A calendar whose query or load fails is skipped rather than reported (`:390-391`,
    /// `:632-633`), which is why a miss reads `Event not found` and not `HTTP 500`.
    fn each_hit<T>(
        &self,
        stores: &[Store],
        uid: &str,
        mut accept: impl FnMut(&Store, Found) -> Option<T>,
    ) -> Option<T> {
        let Ok(body) = calendar_query(None, Some(uid), &CALENDAR_QUERY_PROPS) else {
            return None;
        };
        for store in stores {
            let Ok(entries) = self.wire.report(&store.url, &body) else {
                continue;
            };
            let Some(entry) = entries.first() else {
                continue;
            };
            let Ok(href) = join_url(&store.url, &entry.href) else {
                continue;
            };
            // A server that answers a query without the object's bytes costs v1 one more
            // request per hit — `CalendarObjectResource.load()`, which is where the GET shape
            // the brief warns about actually comes from.
            let raw = match entry.data() {
                Some(text) => text.to_string(),
                None => match self.wire.get(&href) {
                    Ok(object) => object.text,
                    Err(_) => continue,
                },
            };
            let found = Found {
                href,
                raw,
                etag: entry.etag().map(str::to_string),
                schedule_tag: entry.text(SCHEDULE_TAG).map(str::to_string),
            };
            if let Some(hit) = accept(store, found) {
                return Some(hit);
            }
        }
        None
    }

    /// The object itself, for the update and the delete: v1 takes `results[0]` whatever it holds
    /// and re-emits it, so a blob it cannot read is an error on that path rather than a shrug.
    fn found_by_uid(&self, stores: &[Store], uid: &str) -> Option<Found> {
        self.each_hit(stores, uid, |_, found| Some(found))
    }

    /// The bytes to hand to `lines::read_calendar_stream`: the query's inline
    /// `calendar-data`, else v1's `load()` — which the P27 probe caught the library doing
    /// silently, one `GET` of the href, the first time the blob is touched.
    fn found_data(&self, found: &Found) -> Option<String> {
        if !found.raw.is_empty() {
            return Some(found.raw.clone());
        }
        self.wire.get(&found.href).ok().map(|object| object.text)
    }

    /// v1 `_events_matching_title` (`:641-656`): the live window, a case-insensitive substring of
    /// `summary`, then one representative per uid.
    fn matching_title(&self, stores: &[Store], title: &str) -> Vec<VEvent> {
        let now = locale::utc_now();
        let start = shifted(now, -TITLE_PAST_DAYS);
        let end = shifted(now, TITLE_FUTURE_DAYS);
        let needle = title.to_lowercase();
        let matched = self
            .collect(stores, start, end)
            .into_iter()
            .filter(|event| event.summary.to_lowercase().contains(&needle))
            .collect();
        representatives(matched, now)
    }

    /// v1 `list_events` (`:493-512`): the window, the collect, the ascending sort, the head
    /// `limit`, and the three keys — `events`, `count` of what survives the cut, `window`.
    fn page(&self, stores: &[Store], start: Timestamp, end: Timestamp) -> Value {
        let mut events = self.collect(stores, start, end);
        events.sort_by_key(|event| event.dtstart);
        events.truncate(LIST_LIMIT);
        let mut range = Map::new();
        range.insert("start".to_string(), Value::from(iso_utc(start)));
        range.insert("end".to_string(), Value::from(iso_utc(end)));
        let mut out = Map::new();
        out.insert(
            "events".to_string(),
            Value::Array(events.iter().map(event_value).collect()),
        );
        out.insert("count".to_string(), Value::from(events.len()));
        out.insert("window".to_string(), Value::Object(range));
        Value::Object(out)
    }

    /// v1 `get_event`'s uid leg (`:530-536`): the first calendar whose uid query answers with a
    /// blob holding a VEVENT wins; one that answers with an unreadable or VEVENT-less object
    /// (P7's VTODO shadow) is passed over, because `parse_event` returned nothing (`:637-638`).
    fn event_by_uid(&self, stores: &[Store], uid: &str) -> Option<VEvent> {
        self.each_hit(stores, uid, |store, found| {
            parse_event(&found.raw, &store.name)
                .ok()?
                .into_iter()
                .next()
        })
    }
}

/// v1 `_representative_per_uid` (`:678-708`): one row per uid, the soonest occurrence at or
/// after `now` when the series still has one, the latest otherwise. Uid-less rows are passed
/// through, and because v1 appends them inside the grouping loop they precede every
/// representative in the output (P11) — an ordering quirk that survives because it is what the
/// user's ambiguous-title error string is built from.
fn representatives(events: Vec<VEvent>, now: Timestamp) -> Vec<VEvent> {
    let mut groups: Vec<(String, Vec<VEvent>)> = Vec::new();
    let mut out: Vec<VEvent> = Vec::new();
    for event in events {
        if event.uid.is_empty() {
            out.push(event);
            continue;
        }
        match groups.iter_mut().find(|(uid, _)| *uid == event.uid) {
            Some((_, seen)) => seen.push(event),
            None => groups.push((event.uid.clone(), vec![event])),
        }
    }
    for (_, occurrences) in groups {
        let upcoming = occurrences
            .iter()
            .filter(|event| event.dtstart >= now)
            .min_by_key(|event| event.dtstart);
        let best = upcoming.or_else(|| occurrences.iter().max_by_key(|event| event.dtstart));
        if let Some(event) = best {
            out.push(event.clone());
        }
    }
    out
}

/// v1 `get_event`'s single-event shape (`:536`, `:545`, `:551`): one key, the nine-field map.
fn one(event: VEvent) -> Value {
    let mut out = Map::new();
    out.insert("event".to_string(), event_value(&event));
    Value::Object(out)
}

/// v1 `_ambiguous_title_error` (`:710-722`): one self-contained string, because the tool result
/// carries no structured candidate list. The count is of every match, the list of the first ten.
fn ambiguous(title: &str, matches: &[VEvent]) -> String {
    let listed = matches
        .iter()
        .take(AMBIGUOUS_SHOWN)
        .map(|event| format!("{} (uid {})", py_repr(&event.summary), event.uid))
        .collect::<Vec<String>>()
        .join("; ");
    format!(
        "{} events match title {}; pass a uid to disambiguate: {listed}.",
        matches.len(),
        py_repr(title)
    )
}

/// The `DTSTAMP`/date-time form icalendar writes (P44a, P50f): the probe host ran in UTC, so
/// every value v1 sent the library came out as `…Z` with no `TZID` parameter. A naive input is
/// UTC too, because v1's `time_utils.parse_utc` (`:25`) stamps `timezone.utc` on it, so the
/// create path can never produce a local-time or all-day value (`VEVENT` `VALUE=DATE` is
/// read-only for this port — P50a PUTs `DTSTART:20261224T000000Z` for the input `2026-12-24`).
fn wire_date(at: Timestamp) -> String {
    stamp(at)
}

/// v1's `str(value)` (`:337-340`, `_apply_event_updates:411-435`), which the update path runs on
/// every param it writes. Numbers print as they came in, `None` prints `None`, and Python's
/// `True`/`False` are not JSON's lowercase — a caller who sends a boolean gets `"True"` on the
/// wire, exactly as v1's user does.
fn py_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The write-side mirror of `vevent`'s `ical_text` (`vevent.rs:372-393`), measured on icalendar
/// 7.3.0 (P51, re-run 12 Dec as `/private/tmp/caldav-check/probe101.py` because no `oracle51.txt`
/// survived): a backslash, a semicolon and a comma take a backslash, a tab becomes the two
/// characters `\t`, and a newline of any of the three shapes — LF, CR, and **CRLF together** —
/// becomes the two characters `\n`. Nothing is escaped that icalendar leaves alone, so a value
/// that already carries `\q` keeps it.
fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    // icalendar reads a line break before it escapes one, so a CRLF pair is **one** newline and
    // must not come out as two escapes: `'a\rb'`, `'a\nc'` and `'a\r\nb'` all write `a\nb`.
    while let Some(ch) = chars.next() {
        if ch == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
        }
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' | '\r' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// icalendar's `foldline(line, limit=74, fold_sep="\\r\\n ")` (P43 measured on ASCII and on
/// `é`): the whole content line — name, parameters and value together — is cut into chunks of at
/// most 74 **octets**, never inside a multi-byte character, and the chunks are rejoined by CRLF
/// plus one space. So the first physical line is at most 74 octets and every continuation at most
/// 75, which is what the probe transcript shows (`74` then `75`).
fn fold_line(line: &str) -> String {
    const LIMIT: usize = 74;
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = line;
    while rest.len() > LIMIT {
        let mut cut = LIMIT;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let (head, tail) = rest.split_at(cut);
        parts.push(head);
        rest = tail;
    }
    parts.push(rest);
    parts.join("\r\n ")
}

/// One content line as icalendar writes it: the name, no parameters (this port only ever writes
/// properties it has no parameters for), the already-escaped value, folded.
fn wire_line(name: &str, value: &str) -> String {
    let line = format!("{name}:{value}");
    fold_line(line.trim_end_matches([' ', '\t']))
}

/// v1 `str(uuid.uuid4())` (`caldav_handler.py:339`) — the event's own uid, and the `uid` key of
/// the reply (`:372`). It is also the object's file name, but only by way of the library: v1 hands
/// the blob to `save_event` (`:364`), `_find_id_path` lifts the `UID` out of it and writes it back
/// (`caldav/calendarobjectresource.py:1179-1192`, caldav 3.7.0), and `_generate_url` then joins
/// `<id>.ics` onto the collection URL (`:1650-1657`) — P1 measured `PUT …/587b71e2-….ics`. Had the
/// blob carried no `UID` the library would have minted its own `uuid4` there (`:1188-1189`), which
/// is why this port puts the uid in the body as well as in the name: the two must agree.
///
/// A user reads this value out of a tool result and passes it back to `update`, so two creates must
/// not collide: a repeated id overwrites an existing event instead of failing.
///
/// The 128 bits come from the operating system through `ring::rand::SystemRandom` — `ring` is
/// already a direct dependency (`Cargo.toml:76`) and `src/vault.rs:11` uses it the same way, so
/// this adds no crate. The version nibble is 4 and the variant 10xx, and the text is 8-4-4-4-12
/// lowercase, because that is the shape `uuid.uuid4()` writes and `_quote_uid` (`:75`) leaves
/// hex-and-hyphens alone, so the value rides into the URL verbatim.
///
/// The only source is the operating system. A refusal is reported as `None` rather than papered
/// over with a clock and a pid: an id built from `SystemTime` is predictable, and two processes
/// started in the same tick can mint the same one — which for this value means a `PUT` that
/// silently overwrites somebody else's event. `vault.rs:121-125` propagates the identical
/// condition instead of degrading it, and v1's draw sits inside a `try` whose `except` returns an
/// error (`:339`, `:380-382`), so an answer here is the faithful port, not an invention.
fn new_uid() -> Option<String> {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0_u8; 16];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        return None;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let text = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    Some(text)
}

/// The weekday values `vWeekday` accepts (`recur.py:159-176`), with the optional occurrence
/// number `BYDAY=2MO` carries. `vevent`'s rule port has no table like this — its own doc records
/// the missing check (`vevent.rs:428-430`) — so the two rejections v1's `vRecur.from_ical` can
/// raise on a create are restated here rather than duplicated as a parser.
const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// `vRecur.from_ical` (`recur.py:153-215`) for a rule the caller typed, returning what
/// `to_ical()` would then write.
///
/// The canonicalisation itself is not reimplemented here: the rule is handed to `vevent`'s reader
/// through a one-event blob and read back off `VEvent::recurrence`, which is the same
/// `from_ical`/`to_ical` pair (`vevent.rs:414-437`) — upper-cased parts, normalised integers,
/// canonical part order. What `vevent` deliberately does **not** do is reject, because a broken
/// rule on the read side must survive as text; here a rejection is v1's error (`:352-358`), so the
/// two checks icalendar actually raises for — `vFrequency` and `vWeekday` — run first, with
/// `ValueError`'s message text verbatim (P51).
///
/// A rule carrying a line break is not one rule: an RRULE is a single content line, so the first
/// line is what is read.
fn typed_rule(raw: &str, at: Timestamp) -> Result<String, String> {
    let rule = raw.split(['\r', '\n']).next().unwrap_or(raw);
    for part in rule.split(';') {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let typed = name.to_uppercase();
        if typed == "FREQ" {
            let given = value.trim();
            if !FREQUENCIES.contains(&given.to_uppercase().as_str()) {
                return Err(format!("Expected frequency, got: {given}"));
            }
        }
        if typed == "BYDAY" || typed == "WKST" || typed == "BYWEEKDAY" {
            for day in value.split(',') {
                let day = day.trim().to_uppercase();
                let tail = day
                    .trim_start_matches(['+', '-'])
                    .trim_start_matches("0123456789");
                if !WEEKDAYS.contains(&tail) || day.is_empty() {
                    return Err(format!(
                        "Expected weekday abbreviation, got: {}",
                        value.trim()
                    ));
                }
            }
        }
    }
    let probe = format!(
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:rule-probe\r\nDTSTART:{}\r\nRRULE:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        wire_date(at),
        rule
    );
    Ok(parse_event(&probe, "")
        .ok()
        .and_then(|events| events.into_iter().next())
        .and_then(|event| event.recurrence)
        .unwrap_or_else(|| rule.to_uppercase()))
}

/// icalendar's canonical property order, read off the library (P49):
/// `Calendar.canonical_order`, `Event.canonical_order`, `Timezone.canonical_order`. A component
/// kind with no list — `VALARM`, the `STANDARD`/`DAYLIGHT` sub-components of a `VTIMEZONE` — is
/// alphabetical throughout, which is what P24's stored `ACTION`, `DESCRIPTION`, `TRIGGER` shows.
/// Everything after the listed names is sorted by name, so a round-trip re-orders a server's blob
/// exactly as v1's does (P24: an input `PRODID` before `VERSION` comes back the other way).
const CANONICAL_ORDER: [(&str, &[&str]); 3] = [
    (
        "VCALENDAR",
        &[
            "VERSION",
            "PRODID",
            "CALSCALE",
            "METHOD",
            "DESCRIPTION",
            "X-WR-CALDESC",
            "NAME",
            "X-WR-CALNAME",
        ],
    ),
    (
        "VEVENT",
        &[
            "SUMMARY",
            "DTSTART",
            "DTEND",
            "DURATION",
            "DTSTAMP",
            "UID",
            "RECURRENCE-ID",
            "SEQUENCE",
            "RRULE",
            "RDATE",
            "EXDATE",
        ],
    ),
    ("VTIMEZONE", &["TZID"]),
];

fn canonical_order(name: &str) -> &'static [&'static str] {
    CANONICAL_ORDER
        .iter()
        .find(|(kind, _)| *kind == name)
        .map_or(&[][..], |(_, order)| order)
}

/// One parameter run, as `icalendar` writes it: `;NAME=value`, values joined by commas, a value
/// quoted when it holds a comma, a semicolon or a colon (RFC 5545 §3.2), and a parameter with no
/// value at all kept bare — which is how `lines.rs` carries `;QUOTED-PRINTABLE` (`lines.rs:47-48`).
fn param_run(property: &Property) -> String {
    let mut out = String::new();
    for (name, values) in &property.params {
        out.push(';');
        out.push_str(name);
        if values.is_empty() {
            continue;
        }
        out.push('=');
        out.push_str(
            &values
                .iter()
                .map(|value| {
                    if value.contains([',', ';', ':']) {
                        format!("\"{value}\"")
                    } else {
                        value.clone()
                    }
                })
                .collect::<Vec<String>>()
                .join(","),
        );
    }
    out
}

/// One property line, unchanged: the name upper-cased back (the reader lower-cases it,
/// `lines.rs:43-44`), the parameters as read, and the value **verbatim** — it is still the escaped
/// text from the file, so re-escaping it would double every backslash.
fn property_line(property: &Property) -> String {
    fold_line(&format!(
        "{}{}:{}",
        property.name.to_uppercase(),
        param_run(property),
        property.value
    ))
}

/// v1's `ical.to_ical()` over the object it fetched: components in file order, each with its
/// properties in icalendar's order and then its sub-components (P24 keeps `VTIMEZONE` before the
/// two `VEVENT`s, and the `VALARM` inside the first one).
///
/// Unchanged property values pass through byte-for-byte, where `icalendar` decodes and re-encodes
/// them. The two agree on every well-escaped value; they differ only on a stored unknown escape
/// such as `\q`, which icalendar would double. Verbatim is the safer half of that difference, so it
/// is the one taken deliberately.
fn emit_component(component: &Component, out: &mut Vec<String>) {
    out.push(format!("BEGIN:{}", component.name));
    let order = canonical_order(&component.name);
    let mut names: Vec<String> = Vec::new();
    for property in &component.properties {
        let key = property.name.to_uppercase();
        if !names.contains(&key) {
            names.push(key);
        }
    }
    names.sort_by(|left, right| {
        let rank = |name: &str| order.iter().position(|slot| *slot == name);
        match (rank(left), rank(right)) {
            (Some(left), Some(right)) => left.cmp(&right),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => left.cmp(right),
        }
    });
    for name in names {
        for property in component
            .properties
            .iter()
            .filter(|property| property.name.to_uppercase() == name)
        {
            out.push(property_line(property));
        }
    }
    for child in &component.children {
        emit_component(child, out);
    }
    out.push(format!("END:{}", component.name));
}

/// The whole stream. `icalendar` writes no loose properties (a property before the first `BEGIN`
/// is a parse error for it — P52), and a stream whose top-level component is not a `VCALENDAR` is
/// wrapped in one, which is what P28's `PRODID:-//python-caldav//caldav//en_DK` envelope is: the
/// library's own default, added when v1 assigns a bare `VEVENT` back to `event.data`.
const LIBRARY_ENVELOPE: [(&str, &str); 2] = [
    ("VERSION", "2.0"),
    ("PRODID", "-//python-caldav//caldav//en_DK"),
];

/// The whole stream as `icalendar.to_ical()` writes it: no loose properties (a property ahead of
/// the first `BEGIN` is a parse error for the library — P52), top-level components in file order,
/// each closed by its own `END`, and a bare `VEVENT` wrapped in the library's own envelope. That
/// wrapper is what P28's `PRODID:-//python-caldav//caldav//en_DK` is: v1 assigned a bare `VEVENT`
/// back to `event.data`, and the serialiser had to build the calendar around it. No `CALSCALE` is
/// injected, and a top-level property the blob already carried is not written twice.
fn emit_stream(stream: &Stream) -> String {
    let mut lines: Vec<String> = Vec::new();
    let wrapped = stream
        .components
        .first()
        .is_some_and(|root| root.name != "VCALENDAR");
    if wrapped {
        lines.push("BEGIN:VCALENDAR".to_string());
        for property in &stream.loose {
            lines.push(property_line(property));
        }
        for (name, value) in LIBRARY_ENVELOPE {
            if !stream
                .loose
                .iter()
                .any(|property| property.name.eq_ignore_ascii_case(name))
            {
                lines.push(wire_line(name, value));
            }
        }
    }
    for component in &stream.components {
        emit_component(component, &mut lines);
    }
    if wrapped {
        lines.push("END:VCALENDAR".to_string());
    }
    format!("{}\r\n", lines.join("\r\n"))
}

/// v1 `found_event.data` read through the library, which is where P24's injected `DTSTAMP` comes
/// from: `caldav/lib/vcal.py:158` adds one to every `VEVENT`/`VTODO`/`VJOURNAL` in the blob,
/// **only when the blob has no `DTSTAMP` line anywhere** — the guard reads the whole text, not the
/// component, which is why P50d's stored blob keeps its original `DTSTAMP:20260101T000000Z` and
/// P24's second event gets a stamp of its own. Because `to_ical()` sorts after the fix, an injected
/// value lands in the canonical slot — after `DTEND`/`DURATION`, before `UID` — and never at the
/// end, which is what the create bodies of P50a and P50b show.
fn stamp_missing(component: &mut Component, at: Timestamp, present: bool) {
    if present {
        return;
    }
    if matches!(component.name.as_str(), "VEVENT" | "VTODO" | "VJOURNAL")
        && !component
            .properties
            .iter()
            .any(|property| property.name == "dtstamp")
    {
        component.properties.push(Property {
            name: "dtstamp".to_string(),
            params: Vec::new(),
            value: wire_date(at),
        });
    }
    for child in &mut component.children {
        stamp_missing(child, at, present);
    }
}

/// caldav 3.7.0's `save()` (`calendarobjectresource.py:2130-2136`): pop the `SEQUENCE` of the
/// resource's own component — the first `VEVENT` (P44b: the fetched `SEQUENCE:2` is PUT as `3`) —
/// and add it back one higher. An object with no `SEQUENCE` is left without one, and a value that
/// is not a number is not touched, because icalendar hands back a text the `+ 1` would raise on
/// and v1 would answer with that `TypeError` instead of writing.
fn bump_sequence(component: &mut Component) -> bool {
    let Some(index) = component
        .properties
        .iter()
        .position(|property| property.name == "sequence")
    else {
        return true;
    };
    let value = component.properties[index].value.trim();
    let Ok(number) = value.parse::<i64>() else {
        return false;
    };
    component.properties[index].value = (number + 1).to_string();
    true
}

/// v1 `_apply_event_updates` (`:407-437`) on one `VEVENT`. The guards are the asymmetric ones
/// `ports.rs` records: `summary`, `dtstart` and `dtend` write when the key is **present and not
/// null**, so an empty string blanks the property (P27 PUTs `SUMMARY:`), while `location`,
/// `description` and `recurrence` write when the key is present *and* truthy, so an empty string
/// removes it (P27: `LOCATION`, `DESCRIPTION` and `RRULE` gone). Only the first `VEVENT` is
/// touched — v1 `break`s (`:437`) — so P24's `RECURRENCE-ID` override keeps its own title.
fn apply_updates(
    component: &mut Component,
    updates: &Map<String, Value>,
    at: Timestamp,
) -> Result<(), String> {
    let text_of = |key: &str| -> Option<String> {
        updates
            .get(key)
            .filter(|value| !value.is_null())
            .map(|value| py_str(value).to_string())
    };
    let remove = |name: &str, component: &mut Component| {
        component
            .properties
            .retain(|property| property.name != name);
    };
    let write = |name: &str, value: String, component: &mut Component| {
        component.properties.push(Property {
            name: name.to_string(),
            params: Vec::new(),
            value,
        });
    };
    if let Some(summary) = text_of("summary") {
        remove("summary", component);
        write("summary", escape_text(&summary), component);
    }
    if let Some(start) = text_of("dtstart") {
        remove("dtstart", component);
        write("dtstart", wire_date(locale::parse_utc(&start)), component);
    }
    if let Some(end) = text_of("dtend") {
        remove("dtend", component);
        write("dtend", wire_date(locale::parse_utc(&end)), component);
    }
    for (key, name) in [("location", "location"), ("description", "description")] {
        if let Some(value) = updates.get(key) {
            let text = py_str(value);
            remove(name, component);
            if !text.is_empty() && !value.is_null() {
                write(name, escape_text(&text), component);
            }
        }
    }
    if let Some(value) = updates.get("recurrence") {
        remove("rrule", component);
        let text = py_str(value);
        if !text.is_empty() && !value.is_null() {
            // No `try` here in v1 (`:430-435`), so a rejected rule surfaces as the bare
            // `ValueError` text, not create's prefixed `Invalid recurrence rule …`.
            let rule = typed_rule(&text, at)?;
            write("rrule", rule, component);
        }
    }
    Ok(())
}

/// The text `icalendar` puts in its two "components" errors: the blob with the line breaks shown
/// as `\r\n` (P53), cut at 40 characters with ` [...]` when there is more.
fn escaped_head(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace("\r\n", "\\r\\n")
        .replace('\n', "\\n");
    let head: String = escaped.chars().take(40).collect();
    if escaped.chars().count() > 40 {
        return format!("{head} [...]");
    }
    head
}

/// The line icalendar would name in `Content line could not be parsed into parts: '{line}'`. The
/// reader's `LineError` carries no position, so the stream is scanned again with the reader's own
/// line parser: the first line it rejects is the one icalendar rejected, because both are the same
/// grammar (`lines.rs:132-136` records that the two libraries agree everywhere they agree at all).
fn bad_line(raw: &str) -> String {
    for line in unfold(raw) {
        if parse_property(&line).is_err() {
            return line;
        }
    }
    String::new()
}

/// The property name in icalendar's `Property "SUMMARY" does not have a parent component.` (P53):
/// the first content line ahead of any `BEGIN:`, upper-cased the way the message prints it.
fn loose_name(raw: &str) -> String {
    for line in unfold(raw) {
        if line.is_empty() || line.starts_with("BEGIN:") || line.starts_with("END:") {
            continue;
        }
        let name = line
            .split([':', ';'])
            .next()
            .unwrap_or_default()
            .to_uppercase();
        if !name.is_empty() {
            return name;
        }
    }
    String::new()
}

/// v1's `str(exc)` for a blob the library cannot read, message for message (P52, P53). Two of
/// these need the offending line or name, which `LineError` does not carry, so the stream is
/// re-scanned for it — the second pass is the only reason `bad_line` and `loose_name` exist.
fn stream_error(error: &LineError, raw: &str) -> String {
    match error {
        LineError::Empty | LineError::Unterminated => format!(
            "Found no components where exactly one is required: {}",
            escaped_head(raw)
        ),
        LineError::MultipleComponents => format!(
            "Found multiple components where only one is allowed: {}",
            escaped_head(raw)
        ),
        LineError::NoParent => format!(
            "Property \"{}\" does not have a parent component.",
            loose_name(raw)
        ),
        LineError::StrayEnd => "END encountered without an accompanying BEGIN!".to_string(),
        LineError::UnparseableLine | LineError::BadEncoding => format!(
            "Content line could not be parsed into parts: '{}': Invalid content line",
            bad_line(raw)
        ),
    }
}

/// The object the write belongs to: v1 hands `found_event.data` to the caller's `uid`, and the
/// `Found` it carries is either the query's inline `calendar-data` or the library's own `load()`.
fn found_stream(raw: &str) -> Result<Stream, String> {
    read_calendar_stream(raw).map_err(|error| stream_error(&error, raw))
}

/// The first `VEVENT` in `ical.walk()` order — parent before children, children in file order
/// (`lines.rs:77-87`), which is the order v1's `_apply_event_updates` reaches (`:408-437`).
fn first_vevent(component: &mut Component) -> Option<&mut Component> {
    if component.name == "VEVENT" {
        return Some(component);
    }
    for child in &mut component.children {
        if let Some(found) = first_vevent(child) {
            return Some(found);
        }
    }
    None
}

/// What v1 hands the library on create: the fields `create_event` (`:316-359`) settled, after
/// trimming, parsing, choosing the calendar and validating the rule.
struct CreateWire<'a> {
    uid: &'a str,
    summary: &'a str,
    start: Timestamp,
    end: Timestamp,
    at: Timestamp,
    note: Option<&'a str>,
    location: Option<&'a str>,
    rule: Option<&'a str>,
}

/// The create envelope. v1 builds the blob itself (`:337-359`), so its `VEVENT` carries only
/// `SUMMARY`, `DTSTART`, `DTEND`, `UID` (`:344-346`) plus whichever of `RRULE`, `DESCRIPTION` and
/// `LOCATION` were set (`:349-359`), inside `BEGIN:VCALENDAR`/`VERSION:2.0`/
/// `PRODID:-//CaldavHandler//EN`, CRLF throughout, no `SEQUENCE`, `STATUS`, `TRANSP` or `CALSCALE`
/// (P44a, P44f, P50b).
///
/// The wire order is icalendar's `Event.canonical_order`, read off the library at P49 as
/// `('SUMMARY', 'DTSTART', 'DTEND', 'DURATION', 'DTSTAMP', 'UID', 'RECURRENCE-ID', 'SEQUENCE',
/// 'RRULE', 'RDATE', 'EXDATE')` with everything outside that list alphabetical after it, which is
/// why `UID` lands *after* `DTSTAMP` although v1 assigned it before `RRULE`, and why `DESCRIPTION`
/// precedes `LOCATION` (P50b's stored body: `SUMMARY`, `DTSTART`, `DTEND`, `DTSTAMP`, `UID`,
/// `RRULE`).
///
/// The `DTSTAMP` here is the create's own instant, which is what v1 writes at `:349`
/// (`vevent.add("dtstamp", utc_now())`); `caldav/lib/vcal.py:158-165` injects the same instant only
/// when a blob reaches it without one, which is the re-emit path (`stamp_missing`). Either way it
/// reads as the creation instant (P50a stamps `DTSTAMP:20261211T223759Z` on an event starting three
/// days later), hence the `at` field. Every line is folded by `fold_line` at icalendar's own limit, whole line
/// including the property name (P43).
fn create_body(fields: &CreateWire<'_>) -> String {
    let CreateWire {
        uid,
        summary,
        start,
        end,
        at,
        note,
        location,
        rule,
    } = *fields;
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    out.push_str(&wire_line("PRODID", PRODID));
    out.push_str("\r\nBEGIN:VEVENT\r\n");
    out.push_str(&wire_line("SUMMARY", &escape_text(summary)));
    out.push_str(&format!("\r\n{}", wire_line("DTSTART", &wire_date(start))));
    out.push_str(&format!("\r\n{}", wire_line("DTEND", &wire_date(end))));
    out.push_str(&format!("\r\n{}", wire_line("DTSTAMP", &wire_date(at))));
    out.push_str(&format!("\r\n{}", wire_line("UID", uid)));
    if let Some(rule) = rule {
        out.push_str(&format!("\r\n{}", wire_line("RRULE", rule)));
    }
    if let Some(note) = note {
        out.push_str(&format!(
            "\r\n{}",
            wire_line("DESCRIPTION", &escape_text(note))
        ));
    }
    if let Some(location) = location {
        out.push_str(&format!(
            "\r\n{}",
            wire_line("LOCATION", &escape_text(location))
        ));
    }
    out.push_str("\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
    out
}

/// One object name inside one collection: the collection URL, its trailing slash made sure of,
/// the name after it. `join_url` is the wrong tool for a name (`dav.rs:640-644` root-qualifies
/// it); this is the shape `CalendarObjectResource._generate_url` produces when a create has no
/// href yet (`caldav/calendarobjectresource.py:1650-1657`).
fn child_url(collection: &str, name: &str) -> String {
    if collection.ends_with('/') {
        format!("{collection}{name}")
    } else {
        format!("{collection}/{name}")
    }
}

impl CalendarStore for Caldav {
    /// v1 `create_event` (`caldav_handler.py:304-383`). Three discovery `PROPFIND`s and one `PUT`
    /// (P1, P44a), the uid minted locally and used as the object name, and a body v1 built itself —
    /// so no `VEVENT` field defaults, no `TRANSP`, no `SEQUENCE`, no `STATUS`.
    ///
    /// The errors are v1's own, in v1's order: the three required-param strings (`:314-319`) are
    /// answered before any request goes out, while the empty calendar list (`:331-332`) and an
    /// invalid rule (`:360-361`) both come after the three discovery reads, because v1 opens its
    /// client at `:329-330` and only then parses the rule at `:354-359`.
    fn create(&self, event: &EventDraft) -> Value {
        let summary = event.summary.trim();
        let start = event.start.trim();
        let end = event.end.trim();
        if summary.is_empty() {
            return err("Parameter 'summary' is required.");
        }
        if start.is_empty() {
            return err("Parameter 'dtstart' is required (ISO 8601 UTC).");
        }
        if end.is_empty() {
            return err("Parameter 'dtend' is required (ISO 8601 UTC).");
        }
        let rule = event
            .recurrence
            .as_deref()
            .map(str::trim)
            .filter(|rule| !rule.is_empty());
        let started = locale::parse_utc(start);
        let ended = locale::parse_utc(end);
        let at = locale::utc_now();
        let stores = match self.stores() {
            Ok(stores) => stores,
            Err(error) => return error,
        };
        let preferred = match event.calendar.as_deref() {
            Some(name) if !name.is_empty() => name,
            _ => self.calendar.as_str(),
        };
        let store = match self.target(&stores, preferred) {
            Ok(store) => store,
            Err(error) => return error,
        };
        // The uid is drawn before the rule is parsed, because `:339` precedes `:352-358`, and a
        // refusal by the entropy source ends the call as v1's `except Exception` at `:380-382`
        // would: an `{"error": …}` answer, no `PUT`, and no clock-derived imposter in the file name.
        let Some(uid) = new_uid() else {
            return err(ERR_NO_RANDOM);
        };
        // The rule is parsed here rather than at the head of the call because that is where v1
        // parses it — `:354-359`, inside the same `try` that opened the client at `:329-330` —
        // so `Invalid recurrence rule {recurrence!r}: {exc}` (`:360-361`) is an answer the user
        // pays three discovery `PROPFIND`s for, and only the `PUT` is skipped. Getting this
        // order wrong would also let a broken rule mask the empty-list error at `:331-332`.
        let typed = match rule {
            Some(rule) => match typed_rule(rule, at) {
                Ok(typed) => Some(typed),
                Err(message) => {
                    return err(&format!(
                        "Invalid recurrence rule {}: {message}",
                        py_repr(rule)
                    ));
                }
            },
            None => None,
        };
        // v1's two optional texts are `params.get(...) or ""` (`:324-325`): no `strip()`, so a
        // whitespace-only value is written and an empty one is not — `is_empty`, not `is_blank`.
        let body = create_body(&CreateWire {
            uid: &uid,
            summary,
            start: started,
            end: ended,
            at,
            note: event.note.as_deref().filter(|note| !note.is_empty()),
            location: event
                .location
                .as_deref()
                .filter(|location| !location.is_empty()),
            rule: typed.as_deref(),
        });
        // The name is appended to the collection URL rather than resolved against the server
        // root, because that is what the library does: `_generate_url` joins `<id>.ics` onto
        // `self.parent.url` (`caldav/calendarobjectresource.py:1655`, caldav 3.7.0), and a
        // root-qualified PUT would file the event outside every calendar the user can see.
        // `join_url` is deliberately not used for a name — it turns any relative reference into
        // a root-relative path (`dav.rs:640-644`), which is what an XML `<D:href>` usually is.
        let url = child_url(&store.url, &format!("{uid}.ics"));
        match self.wire.put(&url, ICS_TYPE, &body) {
            Ok(_) => {
                let mut out = Map::new();
                out.insert("uid".to_string(), Value::from(uid));
                out.insert("summary".to_string(), Value::from(summary));
                out.insert("dtstart".to_string(), Value::from(iso_utc(started)));
                out.insert("dtend".to_string(), Value::from(iso_utc(ended)));
                out.insert(
                    "recurrence".to_string(),
                    rule.map_or(Value::Null, Value::from),
                );
                out.insert("calendar_name".to_string(), Value::from(store.name.clone()));
                Value::Object(out)
            }
            Err(error) => wire_err(error),
        }
    }

    /// v1 `update_event` (`:439-464`) through `_apply_event_updates` (`:407-437`): resolve the uid,
    /// find the object, re-emit the fetched blob with one `VEVENT` changed, `PUT` it back under the
    /// tag that came with it (P44b), and answer `{"uid": uid, "updated": true}`.
    ///
    /// v1's `_resolve_write_uid` also accepts a `title`, but the seam hands a title to `get` only —
    /// `capability.rs:4620-4631` copies the six writable keys into `updates` and never `title`, so
    /// the title leg of a write is unreachable from this layer and an empty uid is v1's no-target
    /// error (`:664`).
    fn update(&self, uid: &str, updates: &Map<String, Value>) -> Value {
        let uid = uid.trim();
        if uid.is_empty() {
            return err(ERR_NO_TARGET);
        }
        let stores = match self.stores() {
            Ok(stores) => stores,
            Err(error) => return error,
        };
        let Some(found) = self.found_by_uid(&stores, uid) else {
            return err(&format!("Event not found (UID: {uid})"));
        };
        let at = locale::utc_now();
        let raw = self.found_data(&found).unwrap_or_default();
        // `icalendar` reads a blob with no `DTSTAMP` line anywhere as needing one, on every
        // component that takes one (P24, P50d), and caldav's `save()` bumps the `SEQUENCE` of the
        // object's own first `VEVENT` (P44b). Both happen before the write, and both are the
        // library's doing rather than v1's, which is why they are the two places this port cannot
        // simply hand the caller's fields back.
        let present = raw.lines().any(|line| line.starts_with("DTSTAMP:"));
        let mut stream = match found_stream(&raw) {
            Ok(stream) => stream,
            Err(message) => return err(&message),
        };
        for component in &mut stream.components {
            stamp_missing(component, at, present);
        }
        let target = stream.components.iter_mut().find_map(first_vevent);
        let Some(target) = target else {
            return err(&format!("Event not found (UID: {uid})"));
        };
        if let Err(message) = apply_updates(target, updates, at) {
            return err(&message);
        }
        if !bump_sequence(target) {
            return err("unsupported operand type(s) for +: 'int' and 'str'");
        }
        let body = emit_stream(&stream);
        match self.wire.put_if_unchanged(
            &found.href,
            ICS_TYPE,
            &body,
            found.schedule_tag.as_deref(),
            found.etag.as_deref(),
        ) {
            Ok(_) => {
                let mut out = Map::new();
                out.insert("uid".to_string(), Value::from(uid));
                out.insert("updated".to_string(), Value::from(true));
                Value::Object(out)
            }
            Err(error) => wire_err(error),
        }
    }

    /// v1 `delete_event` (`:465-492`): the same three discovery reads, the same uid search, one
    /// `DELETE` of the href the search returned and nothing else — P44d shows the request carrying
    /// no conditional header at all, so a delete wins a race it should not. `{"uid": uid,
    /// "deleted": true}` is the whole answer; there is no verification read afterwards.
    fn delete(&self, uid: &str) -> Value {
        let uid = uid.trim();
        if uid.is_empty() {
            return err(ERR_NO_TARGET);
        }
        let stores = match self.stores() {
            Ok(stores) => stores,
            Err(error) => return error,
        };
        let Some(found) = self.found_by_uid(&stores, uid) else {
            return err(&format!("Event not found (UID: {uid})"));
        };
        match self.wire.delete(&found.href) {
            Ok(()) => {
                let mut out = Map::new();
                out.insert("uid".to_string(), Value::from(uid));
                out.insert("deleted".to_string(), Value::from(true));
                Value::Object(out)
            }
            Err(error) => wire_err(error),
        }
    }

    fn list(&self, start: &str, end: &str) -> Value {
        match self.stores() {
            Ok(stores) => {
                let (from, to) = window(start, end);
                self.page(&stores, from, to)
            }
            Err(error) => error,
        }
    }

    fn get(&self, uid: &str, title: &str) -> Value {
        let uid = uid.trim();
        let title = title.trim();
        if uid.is_empty() && title.is_empty() {
            return err(ERR_NO_TARGET);
        }
        let stores = match self.stores() {
            Ok(stores) => stores,
            Err(error) => return error,
        };
        // v1 tries the uid first and only reads a title when no uid was given (`:531`, `:541`).
        if !uid.is_empty() {
            return match self.event_by_uid(&stores, uid) {
                Some(event) => one(event),
                None => err(&format!("Event not found (UID: {uid})")),
            };
        }
        // A title is a *unique* match or an error naming the candidates (P9): the live window is
        // collapsed to one row per uid first, so a recurring series counts as one candidate.
        let matches = self.matching_title(&stores, title);
        if matches.is_empty() {
            return err(&format!(
                "No event found matching title {}.",
                py_repr(title)
            ));
        }
        if matches.len() > 1 {
            return err(&ambiguous(title, &matches));
        }
        let Some(event) = matches.into_iter().next() else {
            return err(&format!(
                "No event found matching title {}.",
                py_repr(title)
            ));
        };
        one(event)
    }

    /// v1 `find_free_slots` (`:741-742`) and `get_attendees` (`:744-745`) both read
    /// `return {"error": _ERR_OP_UNSUPPORTED}` — a dict, not the bare sentence — so the answer is
    /// the same `{"error": …}` object every other failure at this seam produces (P18).
    fn free_slots(&self, _start: &str, _end: &str) -> Value {
        err(ERR_UNSUPPORTED)
    }

    fn attendees(&self, _uid: &str) -> Value {
        err(ERR_UNSUPPORTED)
    }
}
#[cfg(test)]
mod tests {
    //! Every assertion here is a wire fact, measured against the shipped interpreter
    //! (`/Users/dylangrech/.chalie/venv/bin/python`, icalendar 7.3.0) and the live
    //! `caldav` 3.7.0 client in the probes under `/private/tmp/caldav-keep/probes/`.
    //!
    //! The scripted transport below is the same shape `dav.rs` and `carddav.rs` use: the
    //! replies are queued in the order the calls are paid, and every request is kept, so a
    //! test can say "three `PROPFIND`s and exactly one `PUT`" rather than "a `PUT` happened".
    //!
    //! Four of these tests pin a place where this port and v1 **do not** agree. Each is
    //! labelled `DIVERGENCE` with the v1 path and line, so a future reader cannot mistake the
    //! assertion for a claim of parity:
    //!
    //! 1. `a_naive_value_is_read_as_utc_here_and_as_the_users_zone_in_v1` — the seam's
    //!    `locale::parse_utc` reads a naive value as UTC; v1's `abilities/calendar.py:206-215`
    //!    dateparser reads it in the user's zone.
    //! 2. `a_written_line_drops_trailing_blanks_that_v1_stores` — `wire_line` right-trims the
    //!    content line; icalendar stores the value with its trailing space.
    //! 3. `two_calendars_answer_the_multiple_component_sentence` — the port cuts the escaped
    //!    blob at 40 characters; icalendar cuts the raw blob at
    //!    `97 - len(message) - len("[...]")` and never escapes the breaks it prints.
    //! 4. `a_write_the_server_refuses_travels_as_the_status_error` — v1 swallows a failed
    //!    `DELETE` inside its per-calendar `except` (`caldav_handler.py:482-483`) and answers
    //!    `Event not found`; this port reports the status.
    //!
    //! `a_bare_vevent_is_read_here_and_by_the_library` is the opposite case: the behaviour was
    //! checked against the library and agrees, so it is pinned as parity.

    use std::sync::Mutex;

    use crate::capabilities::ports::{
        HttpReply, HttpRequest, Method, TransportError, TransportKind,
    };

    use super::*;

    // ---------------------------------------------------------------------
    // The scripted transport
    // ---------------------------------------------------------------------

    /// Replies in the order the calls are paid, and every request that came through. Running
    /// out of replies is a transport failure rather than a panic, so a call the port should not
    /// make shows up as a missing request in the assertion instead of as a crash.
    struct Script {
        replies: Mutex<Vec<HttpReply>>,
        calls: Mutex<Vec<HttpRequest>>,
    }

    impl Script {
        fn new(replies: Vec<HttpReply>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies),
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<HttpRequest> {
            self.calls.lock().expect("the script lock").clone()
        }
    }

    impl HttpFetch for Script {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            self.calls
                .lock()
                .expect("the script lock")
                .push(request.clone());
            let mut queued = self.replies.lock().expect("the script lock");
            if queued.is_empty() {
                return Err(TransportError::new(
                    TransportKind::Unreachable,
                    "the script ran out of replies",
                ));
            }
            Ok(queued.remove(0))
        }
    }

    /// The server every fixture speaks to: a root, a principal under it, a calendar home with a
    /// plain collection and one calendar in it, and one object in that calendar.
    const BASE: &str = "https://dav.example.com";
    const PRINCIPAL: &str = "https://dav.example.com/dav/principal/";
    const HOME: &str = "https://dav.example.com/dav/home/";
    const WORK: &str = "https://dav.example.com/dav/home/work/";
    const OBJECT: &str = "https://dav.example.com/dav/home/work/one.ics";

    fn reply(status: u16, text: &str) -> HttpReply {
        let mut reply = HttpReply::ok_json(status, Value::Null);
        reply.text = text.to_string();
        reply
    }

    fn response(href: &str, props: &str) -> String {
        format!(
            "<D:response><D:href>{href}</D:href><D:propstat><D:prop>{props}</D:prop>\
             <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
        )
    }

    fn multistatus(responses: &[String]) -> HttpReply {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\" \
             xmlns:C=\"urn:ietf:params:xml:ns:caldav\">",
        );
        for response in responses {
            xml.push_str(response);
        }
        xml.push_str("</D:multistatus>");
        reply(207, &xml)
    }

    /// An .ics blob as it rides inside `calendar-data`: the parser normalises a bare CR out of
    /// existence, so both halves of every line break go out as character references.
    fn calendar_data(blob: &str) -> String {
        let mut body = String::with_capacity(blob.len());
        for ch in blob.chars() {
            match ch {
                '&' => body.push_str("&amp;"),
                '<' => body.push_str("&lt;"),
                '>' => body.push_str("&gt;"),
                '\r' => body.push_str("&#13;"),
                '\n' => body.push_str("&#10;"),
                other => body.push(other),
            }
        }
        format!("<C:calendar-data>{body}</C:calendar-data>")
    }

    /// The three discovery `PROPFIND`s: root answers the principal, the principal answers the
    /// home, the home lists a plain collection (which must be filtered out) and the calendar.
    fn discovery() -> Vec<HttpReply> {
        vec![
            multistatus(&[response(
                "/dav/",
                "<D:current-user-principal><D:href>/dav/principal/</D:href></D:current-user-principal>",
            )]),
            multistatus(&[response(
                "/dav/principal/",
                "<C:calendar-home-set><D:href>/dav/home/</D:href></C:calendar-home-set>",
            )]),
            multistatus(&[
                response(
                    "/dav/home/",
                    "<D:resourcetype><D:collection/></D:resourcetype>",
                ),
                response(
                    "/dav/home/work/",
                    "<D:resourcetype><D:collection/><C:calendar/></D:resourcetype><D:displayname>Work</D:displayname>",
                ),
            ]),
        ]
    }

    /// The one uid `REPORT` both write paths pay, answering the object inline with a strong ETag
    /// and no Schedule-Tag — which is the case that makes `save()` reach for `If-Match`.
    fn searched(blob: &str, etag: &str) -> HttpReply {
        multistatus(&[response(
            "/dav/home/work/one.ics",
            &format!("<D:getetag>{etag}</D:getetag>{}", calendar_data(blob)),
        )])
    }

    fn methods(calls: &[HttpRequest]) -> Vec<&'static str> {
        calls
            .iter()
            .map(|call| match call.method {
                Method::Get => "GET",
                Method::Post => "POST",
                Method::Patch => "PATCH",
                Method::Put => "PUT",
                Method::Delete => "DELETE",
                Method::Propfind => "PROPFIND",
                Method::Report => "REPORT",
            })
            .collect()
    }

    fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
        request.headers.get(name).and_then(Value::as_str)
    }

    fn body(request: &HttpRequest) -> String {
        request
            .raw
            .as_ref()
            .expect("a DAV request carries a raw body")
            .text
            .clone()
    }

    fn content_type(request: &HttpRequest) -> String {
        request
            .raw
            .as_ref()
            .expect("a DAV request carries a raw body")
            .content_type
            .clone()
    }

    fn draft(summary: &str, start: &str, end: &str) -> EventDraft {
        EventDraft {
            summary: summary.to_string(),
            start: start.to_string(),
            end: end.to_string(),
            note: None,
            location: None,
            calendar: None,
            recurrence: None,
        }
    }

    fn updates(fields: &[(&str, &str)]) -> Map<String, Value> {
        fields
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect()
    }

    /// The property names of the first `VEVENT`, in the order they were written. A nested
    /// component's own lines are not properties of the event, so the depth is tracked: without it
    /// a `VALARM`'s `ACTION` reads as the event's third property and the round-trip test would be
    /// asserting the wrong thing.
    fn event_names(blob: &str) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut depth = 0_usize;
        for line in unfold(blob) {
            if line == "BEGIN:VEVENT" {
                depth = 1;
                continue;
            }
            if line == "END:VEVENT" {
                break;
            }
            if depth == 0 {
                continue;
            }
            let name = line.split([':', ';']).next().unwrap_or(line.as_str());
            match name {
                "BEGIN" => depth += 1,
                "END" => depth -= 1,
                _ if depth == 1 => names.push(name.to_string()),
                _ => {}
            }
        }
        names
    }

    /// The first `VEVENT`'s line for a property name, `None` when it has none.
    fn event_line(blob: &str, name: &str) -> Option<String> {
        let mut inside = false;
        for line in unfold(blob) {
            if line == "BEGIN:VEVENT" {
                inside = true;
                continue;
            }
            if line == "END:VEVENT" {
                break;
            }
            if inside && line.split([':', ';']).next() == Some(name) {
                return Some(line);
            }
        }
        None
    }

    // ---------------------------------------------------------------------
    // 1. create — the transcript, the body, the reply
    // ---------------------------------------------------------------------

    #[test]
    fn create_pays_three_discovery_reads_and_exactly_one_unguarded_put() {
        let script = Script::new([discovery(), vec![reply(201, "")]].concat());
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.create(&draft(" Sparring ", "2026-12-24", "2026-12-24T01:30:00"));
        let calls = script.calls();
        assert_eq!(
            methods(&calls),
            ["PROPFIND", "PROPFIND", "PROPFIND", "PUT"],
            "one PUT after the three discovery reads, and nothing else: {out}"
        );
        assert_eq!(calls[0].url, BASE);
        assert_eq!(header(&calls[0], "Depth"), Some("0"), "the root at Depth 0");
        assert!(
            body(&calls[0]).contains("current-user-principal"),
            "the first read asks for the principal: {}",
            body(&calls[0])
        );
        assert_eq!(calls[1].url, PRINCIPAL);
        assert_eq!(
            header(&calls[1], "Depth"),
            Some("0"),
            "the principal at Depth 0"
        );
        assert!(
            body(&calls[1]).contains("calendar-home-set"),
            "the second read asks for the home: {}",
            body(&calls[1])
        );
        assert_eq!(calls[2].url, HOME);
        assert_eq!(header(&calls[2], "Depth"), Some("1"), "the home at Depth 1");
        for prop in ["resourcetype", "displayname"] {
            assert!(
                body(&calls[2]).contains(prop),
                "the collection list asks for {prop}: {}",
                body(&calls[2])
            );
        }
        let put = &calls[3];
        let uid = out
            .get("uid")
            .and_then(Value::as_str)
            .expect("create answers a uid");
        assert_eq!(
            put.url,
            format!("{WORK}{uid}.ics"),
            "the uid is the file name, and it is the one the reply hands back"
        );
        assert_eq!(content_type(put), ICS_TYPE, "caldav's ICALH content type");
        assert_eq!(
            ICS_TYPE, "text/calendar; charset=\"utf-8\"",
            "the type carries the quoted charset the library writes"
        );
        for guard in ["If-Match", "If-None-Match", "If-Schedule-Tag-Match"] {
            assert!(
                header(put, guard).is_none(),
                "a create has nothing to guard with, so {guard} must not ride: {:?}",
                put.headers
            );
        }
    }

    #[test]
    fn create_answers_exactly_v1s_six_keys_and_hands_the_rule_back_as_typed() {
        let script = Script::new([discovery(), vec![reply(201, "")]].concat());
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let mut event = draft("Sparring", "2026-12-24", "2026-12-24T01:30:00");
        event.recurrence = Some("freq=weekly;count=3".to_string());
        let out = caldav.create(&event);
        let object = out.as_object().expect("create answers an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "calendar_name",
                "dtend",
                "dtstart",
                "recurrence",
                "summary",
                "uid"
            ],
            "v1 `caldav_handler.py:371-378` hands exactly these six keys"
        );
        assert_eq!(out["summary"], "Sparring", "the trimmed summary");
        assert_eq!(out["calendar_name"], "Work", "the calendar the PUT went to");
        assert_eq!(
            out["dtstart"], "2026-12-24T00:00:00+00:00",
            "isoformat() of the aware UTC value v1 serialises"
        );
        assert_eq!(
            out["recurrence"], "freq=weekly;count=3",
            "the reply carries the RAW typed rule …"
        );
        let put = &script.calls()[3];
        assert!(
            body(put).contains("RRULE:FREQ=WEEKLY;COUNT=3"),
            "… while the wire carries icalendar's canonicalised one: {}",
            body(put)
        );
    }

    #[test]
    fn an_empty_calendar_list_answers_the_no_calendars_sentence() {
        let script = Script::new(vec![
            discovery()[0].clone(),
            discovery()[1].clone(),
            multistatus(&[response(
                "/dav/home/",
                "<D:resourcetype><D:collection/></D:resourcetype>",
            )]),
        ]);
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.create(&draft("Sparring", "2026-12-24", "2026-12-24T01:30:00"));
        assert_eq!(
            out["error"], "No calendars found on the CalDAV server.",
            "v1 `caldav_handler.py:331-332` tests the list before `calendars[0]` at `:336`"
        );
        assert_eq!(
            methods(&script.calls()),
            ["PROPFIND", "PROPFIND", "PROPFIND"],
            "and nothing is written"
        );
    }

    #[test]
    fn a_missing_uid_answered_by_the_search_is_v1s_not_found_sentence() {
        let script = Script::new([discovery(), vec![multistatus(&[])]].concat());
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.delete("gone-1");
        assert_eq!(
            out["error"], "Event not found (UID: gone-1)",
            "measured against the live handler: {out}"
        );
        assert_eq!(
            methods(&script.calls()),
            ["PROPFIND", "PROPFIND", "PROPFIND", "REPORT"],
            "the empty answer costs no DELETE"
        );
    }

    // ---------------------------------------------------------------------
    // 2. update and delete — one search each, then the write
    // ---------------------------------------------------------------------

    #[test]
    fn update_pays_one_uid_report_and_puts_under_the_fetched_tag() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\nSUMMARY:Old\r\n\
                       DTSTART:20261224T090000Z\r\nDTEND:20261224T100000Z\r\nDTSTAMP:20260101T000000Z\r\n\
                       SEQUENCE:2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(200, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.update("one", &updates(&[("summary", "New")]));
        let calls = script.calls();
        assert_eq!(
            methods(&calls),
            ["PROPFIND", "PROPFIND", "PROPFIND", "REPORT", "PUT"],
            "three discovery reads, ONE uid search, one write: {out}"
        );
        assert_eq!(
            header(&calls[3], "Depth"),
            Some("1"),
            "a calendar-query REPORT is Depth 1"
        );
        let query = body(&calls[3]);
        assert!(
            query.contains("name=\"UID\""),
            "the search is by uid: {query}"
        );
        assert!(
            !query.contains("<c:time-range"),
            "a uid search carries no time-range: {query}"
        );
        let put = &calls[4];
        assert_eq!(
            put.url, OBJECT,
            "the write goes to the href the search returned"
        );
        assert_eq!(
            header(put, "If-Match"),
            Some("\"tag-1\""),
            "a strong ETag with no Schedule-Tag cached goes out as If-Match"
        );
        assert!(
            header(put, "If-Schedule-Tag-Match").is_none(),
            "and not as the schedule-tag header"
        );
        assert_eq!(content_type(put), ICS_TYPE);
        assert_eq!(out["uid"], "one");
        assert_eq!(out["updated"], Value::Bool(true));
        assert_eq!(out.as_object().expect("an object").len(), 2);
    }

    #[test]
    fn delete_sends_one_unconditional_delete_of_the_found_href() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n\
                       DTSTART:20261224T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(204, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.delete("one");
        let calls = script.calls();
        assert_eq!(
            methods(&calls),
            ["PROPFIND", "PROPFIND", "PROPFIND", "REPORT", "DELETE"],
            "no verification read after the delete: {out}"
        );
        assert_eq!(calls[4].url, OBJECT);
        assert!(calls[4].raw.is_none(), "a DELETE carries no body");
        for guard in ["If-Match", "If-None-Match", "If-Schedule-Tag-Match"] {
            assert!(
                header(&calls[4], guard).is_none(),
                "P44d shows v1's delete carrying no precondition at all"
            );
        }
        assert_eq!(
            out.as_object().expect("v1 answers two keys").len(),
            2,
            "v1 `caldav_handler.py:481` returns {{'uid': uid, 'deleted': True}} — not a \
             `deleted` key holding the uid: {out}"
        );
        assert_eq!(out["uid"], "one");
        assert_eq!(out["deleted"], Value::Bool(true));
    }

    #[test]
    fn a_write_the_server_refuses_travels_as_the_status_error() {
        // DIVERGENCE, labelled here so the shape is not mistaken for v1's:
        // v1's `_find_event_by_uid` loop wraps each calendar in `except Exception: continue`
        // (`/Users/dylangrech/.chalie/app/backend/capabilities/mail_capability/caldav_handler.py:482-483`),
        // so a DELETE the server refuses is swallowed and the call ends at
        // `{"error": "Event not found (UID: …)"}` (`:484`). This port reports the status.
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n\
                       DTSTART:20261224T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(404, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.delete("one");
        assert_eq!(
            out["error"],
            format!("HTTP 404 from {OBJECT}"),
            "dav.rs:141's own sentence, handed on unmodified"
        );
        assert_eq!(methods(&script.calls()).len(), 5);
    }

    // ---------------------------------------------------------------------
    // 3. the envelope this port writes
    // ---------------------------------------------------------------------

    #[test]
    fn the_written_envelope_is_summary_start_end_stamp_uid_then_alphabetical() {
        let at = locale::parse_utc("2026-12-11T22:37:59Z");
        let body = create_body(&CreateWire {
            uid: "587b71e2-1a2b-4c3d-8e9f-0123456789ab",
            summary: "Sparring",
            start: locale::parse_utc("2026-12-24"),
            end: locale::parse_utc("2026-12-24T01:30:00"),
            at,
            note: Some("with gloves"),
            location: Some("Gym"),
            rule: Some("FREQ=WEEKLY;BYDAY=MO"),
        });
        assert_eq!(
            event_names(&body),
            [
                "SUMMARY",
                "DTSTART",
                "DTEND",
                "DTSTAMP",
                "UID",
                "RRULE",
                "DESCRIPTION",
                "LOCATION"
            ],
            "icalendar's canonical_order first, then alphabetical (P50b)"
        );
        assert_eq!(
            event_line(&body, "DTSTART").as_deref(),
            Some("DTSTART:20261224T000000Z"),
            "a naive date is UTC midnight, not a local one, and not a DATE value"
        );
        assert_eq!(
            event_line(&body, "DTSTAMP").as_deref(),
            Some("DTSTAMP:20261211T223759Z"),
            "the creation instant, which v1 assigns itself at `caldav_handler.py:349`"
        );
        assert_eq!(
            event_line(&body, "UID").as_deref(),
            Some("UID:587b71e2-1a2b-4c3d-8e9f-0123456789ab"),
            "never an envelope without a UID"
        );
        assert!(
            !body.contains("TZID"),
            "this port writes no time zone reference"
        );
        assert!(!body.contains("VALUE=DATE"), "and never an all-day value");
        assert!(
            !body.contains("CALSCALE") && !body.contains("SEQUENCE") && !body.contains("TRANSP"),
            "v1 builds the blob itself: no defaults beyond the four lines it assigns"
        );
        assert!(
            body.starts_with(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//CaldavHandler//EN\r\nBEGIN:VEVENT\r\n"
            ),
            "the envelope v1 builds at `:340-343` and `:344-349`: {body}"
        );
        assert!(body.ends_with("\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"));
    }

    #[test]
    fn a_naive_value_is_read_as_utc_here_and_as_the_users_zone_in_v1() {
        // DIVERGENCE (pre-existing, and not this file's to settle): the seam's
        // `services/locale.rs:476-492` reads a naive or date-only value as UTC. v1's tool layer
        // runs it through dateparser in the user's own zone first —
        // `/Users/dylangrech/.chalie/app/backend/abilities/calendar.py:202-218` with
        // `"TIMEZONE": get_timezone_name(), "TO_TIMEZONE": "UTC"`, applied to `dtstart` and
        // `dtend` at `:190` — and `/private/tmp/caldav-check/probe103.py` measured today, on the
        // shipped interpreter, that `2027-01-01T00:00:00` lands on `2026-12-31T23:00:00Z` and
        // `2026-12-24` on `2026-12-23T23:00:00Z` for a Malta user. The two agree on `2026-12-24T01:30:00Z`.
        let body = create_body(&CreateWire {
            uid: "u",
            summary: "s",
            start: locale::parse_utc("2026-12-24"),
            end: locale::parse_utc("2027-01-01T00:00:00"),
            at: locale::parse_utc("2026-12-11T22:37:59Z"),
            note: None,
            location: None,
            rule: None,
        });
        assert_eq!(
            event_line(&body, "DTSTART").as_deref(),
            Some("DTSTART:20261224T000000Z")
        );
        assert_eq!(
            event_line(&body, "DTEND").as_deref(),
            Some("DTEND:20270101T000000Z"),
            "here a naive instant is UTC, where v1 would write 20261231T230000Z"
        );
    }

    #[test]
    fn a_trailing_zulu_is_honoured_here_and_by_v1() {
        // The trap P31 was written up as: v1 strips the `Z` and reads the rest as local. Measured
        // again today (`/private/tmp/caldav-check/probe103.py`, `/Users/dylangrech/.chalie/venv/bin/python`,
        // dateparser 1.5.0, `TIMEZONE=Europe/Malta`, `TO_TIMEZONE=UTC`) that is NOT what v1 does:
        // `2027-01-01T00:00:00Z` comes back as `2027-01-01T00:00:00+00:00`. v1's own
        // `services/time_utils.py:34` is the same rule again — `.replace('Z', '+00:00')`. So this
        // port matches on the Zulu form and diverges only on the naive one, above.
        let body = create_body(&CreateWire {
            uid: "u",
            summary: "s",
            start: locale::parse_utc("2027-01-01T00:00:00Z"),
            end: locale::parse_utc("2027-01-01T01:00:00Z"),
            at: locale::parse_utc("2026-12-11T22:37:59Z"),
            note: None,
            location: None,
            rule: None,
        });
        assert_eq!(
            event_line(&body, "DTSTART").as_deref(),
            Some("DTSTART:20270101T000000Z"),
            "the Z is not stripped and the value is not localised"
        );
    }

    // ---------------------------------------------------------------------
    // 4. re-serialisation of a fetched blob
    // ---------------------------------------------------------------------

    #[test]
    fn an_update_bumps_the_sequence_and_rewrites_only_the_touched_event() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\nSUMMARY:Old\r\n\
                       DTSTART:20261224T090000Z\r\nDTEND:20261224T100000Z\r\nDTSTAMP:20260101T000000Z\r\n\
                       SEQUENCE:2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(200, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        caldav.update("one", &updates(&[("summary", "New")]));
        let put = &script.calls()[4];
        let written = body(put);
        assert_eq!(
            event_line(&written, "SEQUENCE").as_deref(),
            Some("SEQUENCE:3"),
            "caldav 3.7.0's `save()` pops the first VEVENT's SEQUENCE and adds one (P44b): {written}"
        );
        assert_eq!(
            event_line(&written, "SUMMARY").as_deref(),
            Some("SUMMARY:New"),
            "the replacement lands where canonical order puts it, not at the end"
        );
        assert_eq!(
            event_line(&written, "DTSTAMP").as_deref(),
            Some("DTSTAMP:20260101T000000Z"),
            "a blob that already carries a DTSTAMP keeps it — the guard reads the whole text"
        );
        assert_eq!(
            event_names(&written),
            ["SUMMARY", "DTSTART", "DTEND", "DTSTAMP", "UID", "SEQUENCE"],
            "and the rest of the event is re-emitted in icalendar's order: {written}"
        );
    }

    #[test]
    fn a_stamp_is_injected_only_when_the_blob_has_none_at_all() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n\
                       DTSTART;TZID=Europe/Malta:20261224T090000\r\nEND:VEVENT\r\n\
                       BEGIN:VEVENT\r\nUID:two\r\nRECURRENCE-ID:20261231T070000Z\r\n\
                       DTSTART:20261231T070000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(200, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        caldav.update("one", &updates(&[]));
        let written = body(&script.calls()[4]);
        let events: Vec<Vec<String>> = {
            let mut groups: Vec<Vec<String>> = Vec::new();
            let mut current: Vec<String> = Vec::new();
            for line in unfold(&written) {
                if line == "BEGIN:VEVENT" {
                    current = Vec::new();
                } else if line == "END:VEVENT" {
                    groups.push(std::mem::take(&mut current));
                } else {
                    current.push(line);
                }
            }
            groups
        };
        assert_eq!(
            events.len(),
            2,
            "both events survive the round trip: {written}"
        );
        for group in &events {
            assert!(
                group.iter().any(|line| line.starts_with("DTSTAMP:")),
                "vcal.py:158 stamps EVERY event of a blob that has no stamp anywhere (P24): {written}"
            );
        }
    }

    #[test]
    fn a_new_start_drops_the_fetched_time_zone() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n\
                       DTSTART;TZID=Europe/Malta:20261224T090000\r\nDTEND:20261224T100000Z\r\n\
                       DTSTAMP:20260101T000000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(200, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        caldav.update("one", &updates(&[("dtstart", "2026-12-25T10:00:00Z")]));
        let written = body(&script.calls()[4]);
        assert_eq!(
            event_line(&written, "DTSTART").as_deref(),
            Some("DTSTART:20261225T100000Z"),
            "the replacement is written bare and in Zulu form, so the fetched TZID is gone: {written}"
        );
    }

    #[test]
    fn everything_the_port_does_not_understand_survives_the_round_trip() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//x//x//EN\r\nBEGIN:VTIMEZONE\r\n\
                       TZID:Europe/Malta\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\n\
                       TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
                       BEGIN:VEVENT\r\nUID:one\r\nSUMMARY:Old\r\nDTSTART:20261224T090000Z\r\n\
                       DTSTAMP:20260101T000000Z\r\nCATEGORIES:Sport,Training\r\n\
                       X-CUSTOM:kept\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\n\
                       END:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:two\r\n\
                       SUMMARY:Override\r\nDTSTART:20261231T070000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new(
            [
                discovery(),
                vec![searched(fetched, "\"tag-1\""), reply(200, "")],
            ]
            .concat(),
        );
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        caldav.update("one", &updates(&[("summary", "New")]));
        let written = body(&script.calls()[4]);
        let lines: Vec<String> = unfold(&written);
        for marker in [
            "BEGIN:VTIMEZONE",
            "TZID:Europe/Malta",
            "BEGIN:STANDARD",
            "TZOFFSETFROM:+0200",
            "END:VTIMEZONE",
            "X-CUSTOM:kept",
            "BEGIN:VALARM",
            "ACTION:DISPLAY",
            "TRIGGER:-PT15M",
            "END:VALARM",
        ] {
            assert!(
                lines.iter().any(|line| line == marker),
                "`{marker}` did not survive the re-serialisation: {written}"
            );
        }
        assert!(
            lines.iter().any(|line| line == "CATEGORIES:Sport,Training"),
            "a repeated-value property is handed back verbatim, commas and all: {written}"
        );
        assert!(
            lines.iter().any(|line| line == "SUMMARY:Override"),
            "the second VEVENT is kept, and untouched — v1 breaks after the first (`:437`)"
        );
        let zone = lines
            .iter()
            .position(|line| line == "BEGIN:VTIMEZONE")
            .expect("the timezone is there");
        let first = lines
            .iter()
            .position(|line| line == "BEGIN:VEVENT")
            .expect("an event is there");
        assert!(
            zone < first,
            "components keep their file order, so VTIMEZONE stays ahead (P24): {written}"
        );
        assert_eq!(
            event_names(&written),
            [
                "SUMMARY",
                "DTSTART",
                "DTSTAMP",
                "UID",
                "CATEGORIES",
                "X-CUSTOM"
            ],
            "the changed event's own properties are re-emitted in icalendar's order: {written}"
        );
        assert!(
            !written.contains("SUMMARY:Old"),
            "and the old title is gone rather than duplicated: {written}"
        );
    }

    #[test]
    fn a_sequence_that_is_not_a_number_refuses_the_write() {
        let fetched = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n\
                       DTSTART:20261224T090000Z\r\nSEQUENCE:soon\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let script = Script::new([discovery(), vec![searched(fetched, "\"tag-1\"")]].concat());
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        let out = caldav.update("one", &updates(&[]));
        assert_eq!(
            out["error"], "unsupported operand type(s) for +: 'int' and 'str'",
            "the TypeError Python raises at `calendarobjectresource.py:2135`, and no write"
        );
        assert_eq!(methods(&script.calls()).len(), 4, "the PUT never happens");
    }

    // ---------------------------------------------------------------------
    // 5. the line grammar: escape, fold, and the reader that has to match them
    // ---------------------------------------------------------------------

    #[test]
    fn escaping_is_icalendars_write_side() {
        assert_eq!(escape_text("back\\slash"), "back\\\\slash");
        assert_eq!(escape_text("semi;colon"), "semi\\;colon");
        assert_eq!(escape_text("comma,text"), "comma\\,text");
        assert_eq!(
            escape_text("colon:value"),
            "colon:value",
            "a colon is not escaped"
        );
        assert_eq!(escape_text("quote\"d"), "quote\"d", "nor is a double quote");
        assert_eq!(escape_text("  pad  "), "  pad  ", "nor is padding touched");
        assert_eq!(
            escape_text("tab\there"),
            "tab\\there",
            "P51: a tab takes `\\t`, and the text after it survives"
        );
        assert_eq!(escape_text("a\nb"), "a\\nb", "LF");
        assert_eq!(escape_text("a\rb"), "a\\nb", "CR");
        assert_eq!(
            escape_text("a\r\nb"),
            "a\\nb",
            "and CRLF is ONE newline, not two"
        );
        assert_eq!(
            escape_text("a\n\rb"),
            "a\\n\\nb",
            "LF-then-CR is two, though"
        );
        assert_eq!(
            escape_text("literal\\Nnewline"),
            "literal\\\\Nnewline",
            "an escape the caller typed is kept, backslash and all"
        );
    }

    #[test]
    fn a_long_line_folds_at_74_octets_with_a_space_continuation() {
        let value = "x".repeat(100);
        let line = wire_line("SUMMARY", &value);
        let physical: Vec<&str> = line.split("\r\n").collect();
        assert_eq!(physical.len(), 2, "one fold: {line}");
        assert_eq!(physical[0], format!("SUMMARY:{}", "x".repeat(66)));
        assert_eq!(
            physical[0].len(),
            74,
            "the limit is the whole line, name included"
        );
        assert_eq!(physical[1], format!(" {}", "x".repeat(34)));
        assert_eq!(
            physical[1].len(),
            35,
            "the continuation carries its own leading space"
        );

        // P43 measured 74 then 75 for `é`: the cut is on octets, and a continuation line is
        // allowed one character more because the space is part of it.
        let value = "é".repeat(40);
        let line = wire_line("SUMMARY", &value);
        let physical: Vec<&str> = line.split("\r\n").collect();
        assert_eq!(
            physical[0].len(),
            74,
            "74 octets, never a split inside a character"
        );
        assert_eq!(physical[0], format!("SUMMARY:{}", "é".repeat(33)));
        assert_eq!(physical[1], format!(" {}", "é".repeat(7)));

        // And the cut that would land inside a character walks back off it.
        let line = wire_line("SUMMARY", &format!("{}{}", "a".repeat(65), "é".repeat(5)));
        let physical: Vec<&str> = line.split("\r\n").collect();
        assert_eq!(
            physical[0].len(),
            73,
            "byte 74 is mid-`é`, so the cut is 73"
        );
        assert_eq!(physical[1], format!(" {}", "é".repeat(5)));
    }

    #[test]
    fn what_this_port_escapes_the_reader_unescapes() {
        // The round trip the two halves of one grammar must survive: `escape_text` + `fold_line`
        // write the line, `vevent`'s `ical_text` (`vevent.rs:372-393`, reached through
        // `parse_event`) reads it back. If either side moves, this test moves with it — which is
        // the point of writing it against the reader rather than against a copy of it.
        let read_back = |text: &str| -> String {
            let blob = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:round-trip\r\n{}\r\n\
                 DTSTART:20261224T000000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                wire_line("SUMMARY", &escape_text(text))
            );
            parse_event(&blob, "Work")
                .expect("the writer's own blob reads back")
                .first()
                .expect("and yields one event")
                .summary
                .clone()
        };
        assert_eq!(read_back("plain"), "plain");
        assert_eq!(
            read_back("back\\slash;semi,comma"),
            "back\\slash;semi,comma"
        );
        assert_eq!(read_back("a\nb"), "a\nb");
        assert_eq!(
            read_back("a\rb"),
            "a\nb",
            "a CR cannot come back as a CR: it was written as the LF escape"
        );
        assert_eq!(read_back("a\r\nb"), "a\nb");
        assert_eq!(
            read_back(&"x".repeat(200)),
            "x".repeat(200),
            "across a fold"
        );
        assert_eq!(
            read_back(&"é".repeat(120)),
            "é".repeat(120),
            "across a multi-byte fold"
        );
        assert_eq!(
            read_back("tab\there"),
            "tab\\there",
            "DIVERGENCE BY DESIGN, and asymmetric in v1 too: icalendar escapes `\\t` on the way \
             out and `vText` never reads that escape back (`vevent.rs:380-390`) — an unknown \
             escape keeps its backslash"
        );
    }

    #[test]
    fn a_written_line_drops_trailing_blanks_that_v1_stores() {
        // DIVERGENCE, pinned rather than fixed: `wire_line` right-trims spaces and tabs off the
        // line it folds. icalendar does not — `probe102.py` (same interpreter, 7.3.0) stored
        // `LOCATION:  pad  ` and the continuation ` xxxxx tail ` with their trailing spaces
        // intact, and v1 hands the library the value untrimmed (`caldav_handler.py:324-325`,
        // `params.get(...) or ""` with no `strip()`). A create with a trailing space in the
        // description is therefore a byte shorter here than there.
        let line = wire_line("DESCRIPTION", &escape_text("tail "));
        assert_eq!(line, "DESCRIPTION:tail");
        let body = create_body(&CreateWire {
            uid: "u",
            summary: "s",
            start: locale::parse_utc("2026-12-24"),
            end: locale::parse_utc("2026-12-24T01:00:00"),
            at: locale::parse_utc("2026-12-11T22:37:59Z"),
            note: Some("padded "),
            location: None,
            rule: None,
        });
        assert_eq!(
            event_line(&body, "DESCRIPTION").as_deref(),
            Some("DESCRIPTION:padded"),
            "v1 would have stored `DESCRIPTION:padded `"
        );
    }

    // ---------------------------------------------------------------------
    // 6. the blobs the library cannot read
    // ---------------------------------------------------------------------

    #[test]
    fn empty_and_unterminated_answer_the_no_component_sentence() {
        assert_eq!(
            found_stream("").expect_err("nothing to read"),
            "Found no components where exactly one is required: ",
            "the trailing space is icalendar's own (`p100.txt`, case B)"
        );
        assert_eq!(
            found_stream("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n").expect_err("no END"),
            "Found no components where exactly one is required: BEGIN:VCALENDAR\\r\\nVERSION:2.0\\r\\n",
            "the break shapes are named as escapes"
        );
    }

    #[test]
    fn a_stray_end_a_loose_property_and_a_bad_line_answer_their_own_sentences() {
        assert_eq!(
            found_stream("END:VCALENDAR\r\n").expect_err("nothing open"),
            "END encountered without an accompanying BEGIN!"
        );
        assert_eq!(
            found_stream("SUMMARY:loose\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")
                .expect_err("no parent"),
            "Property \"SUMMARY\" does not have a parent component."
        );
        assert_eq!(
            found_stream("GARBAGE\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").expect_err("no colon"),
            "Content line could not be parsed into parts: 'GARBAGE': Invalid content line"
        );
    }

    #[test]
    fn two_calendars_answer_the_multiple_component_sentence() {
        // DIVERGENCE in the run that follows the sentence. icalendar formats these two errors
        // with `_format_error` (`lib:cal/component.py:597-604`): it slices the **raw** blob at
        // `97 - len(message) - len("[...]")` — 41 characters here — and prints the breaks as
        // breaks. This port escapes them and cuts the escaped text at 40 (`escaped_head`), so the
        // two names differ in both length and shape: measured `…END:VCALEND [...]` against
        // `/private/tmp/caldav-check/p100.txt` and `probe106.py`, pinned below as this port writes it.
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";
        assert_eq!(
            found_stream(raw).expect_err("two is not one"),
            "Found multiple components where only one is allowed: \
             BEGIN:VCALENDAR\\r\\nVERSION:2.0\\r\\nEND:VC [...]"
        );
        assert_eq!(
            escaped_head(raw).chars().count(),
            46,
            "40 kept, then the six characters of ` [...]`"
        );
    }

    #[test]
    fn a_bare_vevent_is_read_here_and_by_the_library() {
        // Parity, not a shortcut: `Calendar.from_ical("BEGIN:VEVENT…END:VEVENT")` returns the
        // component (P52, and again in `p100.txt` case B `bare-vevent -> OK`), so the blob is not
        // an error — and `emit_stream` then has to build the calendar around it, which is P28's
        // `PRODID:-//python-caldav//caldav//en_DK`.
        let stream = found_stream("BEGIN:VEVENT\r\nUID:u\r\nSUMMARY:s\r\nEND:VEVENT\r\n")
            .expect("one component, of its own kind");
        assert_eq!(stream.components.len(), 1);
        assert_eq!(stream.components[0].name, "VEVENT");
        let written = emit_stream(&stream);
        assert!(
            written.starts_with(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//python-caldav//caldav//en_DK\r\n"
            ),
            "the library's own envelope, not v1's: {written}"
        );
        assert!(written.contains("BEGIN:VEVENT\r\n"));
        assert!(written.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
    }

    // ---------------------------------------------------------------------
    // 7. the two fixes this file carries
    // ---------------------------------------------------------------------

    #[test]
    fn the_unsupported_operations_answer_an_error_object() {
        // v1 `caldav_handler.py:741-742` and `:744-745` both `return {"error": _ERR_OP_UNSUPPORTED}`
        // — a dict. A bare string here would be a different JSON document at the tool boundary.
        let script = Script::new(Vec::new());
        let caldav = Caldav::new(
            BASE.to_string(),
            String::new(),
            Arc::clone(&script) as Arc<dyn HttpFetch>,
        );
        for out in [
            caldav.free_slots("2026-12-24", "2026-12-25"),
            caldav.attendees("one"),
        ] {
            let object = out
                .as_object()
                .expect("the answer is an object, not a string");
            assert_eq!(
                object.keys().map(String::as_str).collect::<Vec<&str>>(),
                ["error"],
                "one key, exactly as v1's dict has one"
            );
            assert_eq!(object["error"], ERR_UNSUPPORTED);
            assert!(!out.is_string(), "not the bare sentence {out}");
        }
        assert!(
            script.calls().is_empty(),
            "and neither operation touches the network"
        );
    }

    #[test]
    fn a_new_uid_is_the_uuid4_shape_the_library_puts_in_the_url() {
        let uid = new_uid().expect("the OS entropy source answers in a test");
        assert_eq!(uid.len(), 36, "{uid}");
        let groups: Vec<usize> = uid.split('-').map(str::len).collect();
        assert_eq!(groups, [8, 4, 4, 4, 12], "8-4-4-4-12: {uid}");
        assert!(
            uid.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-'),
            "hex and hyphens only: {uid}"
        );
        assert_eq!(
            uid,
            uid.to_lowercase(),
            "and lowercase, as `str(uuid.uuid4())` writes it"
        );
        assert_eq!(&uid[14..15], "4", "the version nibble");
        assert!(
            ["8", "9", "a", "b"].contains(&&uid[19..20]),
            "the variant is 10xx: {uid}"
        );
        let once = new_uid().expect("the OS entropy source answers in a test");
        let twice = new_uid().expect("the OS entropy source answers in a test");
        assert_ne!(once, twice, "two mints differ — the value names a file");
        let mut fifty: Vec<String> = (0..50)
            .map(|_| new_uid().expect("the OS entropy source answers in a test"))
            .collect();
        fifty.sort_unstable();
        fifty.dedup();
        assert_eq!(fifty.len(), 50, "no collision in fifty");
    }
}
