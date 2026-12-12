//! The event half of v1 `caldav_handler.py`: `parse_event` (`:220-301`) turns one CalDAV ICS
//! blob into the nine-key event map every caller reads, `_make_date_utc` (`:130-138`) puts each
//! value on the UTC clock, and `_serialize_event` (`:723-730`) writes the two instants as
//! `isoformat()`.
//!
//! The line grammar belongs to [`super::lines`]. What lives here is everything `icalendar` does
//! to the *values*, and it was probed rather than guessed. First against icalendar 7.3.3 in a
//! throwaway venv, then re-run 11 Dec against **7.3.0 in the shipped product's own interpreter**
//! (`/Users/dylangrech/.chalie/venv/bin/python`) — every behaviour below holds on both, including
//! the escaped-semicolon echo of a broken rule. v1 only *floors* the dependency
//! (`backend/pyproject.toml:56`: `icalendar>=5.0.0`), so the installed version is the contract.
//! Four of those behaviours are not what a reasonable reader would assume:
//!
//! - a `TZID` that cannot be resolved is dropped silently and the value read as floating, which
//!   `_make_date_utc` then reads as UTC — a bad zone never fails a parse;
//! - a value that fails its type check is not dropped: the property stays, *broken*, and reading
//!   `.dt` off it raises. On `DTSTART`/`DTEND` that escapes `parse_event` into the caller's
//!   per-event `except` (`:193-199`), so the event is lost with a warning; on `DURATION` v1's own
//!   `except` swallows it and `dtend` falls back to `dtstart`; on `RRULE` the caller's `except`
//!   leaves `recurrence` unset, except that a broken property's `to_ical()` *does* work and
//!   returns its input with every `;` escaped, so `recurrence` carries the raw text;
//! - `TZID` beats a trailing `Z`: `;TZID=Europe/Malta:…T090000Z` is 09:00 on the island, not
//!   09:00 UTC;
//! - `RRULE` is not echoed. Its parts are upper-cased, deduplicated, typed and re-emitted in a
//!   canonical order.
//!
//! Two divergences from the reference are deliberate and noted where they sit: a local time that
//! the zone's daylight-saving switch skips over lands on the far side of the gap here (jiff)
//! rather than keeping the pre-gap offset (Python's `zoneinfo`), and an invalid weekday or month
//! name in a rule is passed through rather than breaking the rule.

use laravel::time::{SignedDuration, Timestamp, civil, tz};
use serde_json::Value;

use super::lines::{Component, LineError, Property, read_calendar_stream};

/// `icalendar`'s `vRecur.canonical_order` (`prop/recur/recur.py:118-136`): the parts are
/// re-emitted in this order whatever the server sent, because Mac iCal ignores a rule whose
/// `FREQ` is not first. A part outside this list sorts after it, in the order it appeared.
const CANONICAL_RULE_PARTS: [&str; 17] = [
    "RSCALE",
    "FREQ",
    "UNTIL",
    "COUNT",
    "INTERVAL",
    "BYSECOND",
    "BYMINUTE",
    "BYHOUR",
    "BYDAY",
    "BYWEEKDAY",
    "BYMONTHDAY",
    "BYYEARDAY",
    "BYWEEKNO",
    "BYMONTH",
    "BYSETPOS",
    "WKST",
    "SKIP",
];

/// The parts `vRecur.types` runs through `vInt` (`recur.py:140-152`), which is why `COUNT=+3`
/// comes back as `COUNT=3` and `COUNT=abc` makes the whole rule unreadable.
const INTEGER_RULE_PARTS: [&str; 9] = [
    "COUNT",
    "INTERVAL",
    "BYSECOND",
    "BYMINUTE",
    "BYHOUR",
    "BYWEEKNO",
    "BYMONTHDAY",
    "BYYEARDAY",
    "BYSETPOS",
];

/// The parts `vRecur.types` runs through `vFrequency` or `vWeekday` (`recur.py:153-158`), both of
/// which read their value back in upper case: `freq=daily;byday=mo` is a `FREQ=DAILY;BYDAY=MO`.
const UPPERCASE_RULE_PARTS: [&str; 4] = ["FREQ", "WKST", "BYDAY", "BYWEEKDAY"];

/// The `FREQ` values `vFrequency` accepts (`recur.py:106-113`). Anything else breaks the rule.
pub(crate) const FREQUENCIES: [&str; 7] = [
    "SECONDLY", "MINUTELY", "HOURLY", "DAILY", "WEEKLY", "MONTHLY", "YEARLY",
];

/// Python's `datetime.isoformat()` on an aware UTC value. `%.f` prints nothing when there are no
/// microseconds, and every instant a `VEVENT` can carry is whole-second: the two date forms are
/// whole seconds and [`duration`] only ever adds whole seconds. So the output can never drift
/// from the six digits Python prints.
const ISO_UTC: &str = "%Y-%m-%dT%H:%M:%S%.f%:z";

/// Python's `datetime.isoformat()` on an aware UTC value. Whole-second instants print
/// exactly as Python prints them, which is all a VEVENT can carry: see [`ISO_UTC`].
#[must_use]
fn iso_utc(at: Timestamp) -> String {
    at.strftime(ISO_UTC).to_string()
}

/// Why an ICS blob yields no events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventError {
    /// The blob is not a readable iCalendar stream — see [`super::lines::read_calendar_stream`].
    Line(LineError),
    /// `DTSTART` or `DTEND` is present but its value fails icalendar's type check. v1 lets that
    /// raise out of `parse_event` (`:241`, `:249`) and the caller drops the event and logs
    /// (`:193-199`), so the whole blob is the unit that fails, exactly as it is here.
    BadDate,
}

/// One `VEVENT`, in the shape v1's map carries (`:286-296`). v1 keeps real `datetime` objects in
/// `dtstart`/`dtend` and converts them at the tool boundary; v2 keeps the instant typed here so
/// the sort at `:503` works on the clock, and [`VEvent::to_value`] writes the `isoformat()` that
/// `_serialize_event` would have written — which makes that method an identity in v2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VEvent {
    pub uid: String,
    pub summary: String,
    pub dtstart: Timestamp,
    pub dtend: Timestamp,
    pub location: Option<String>,
    pub attendees: Vec<String>,
    pub recurrence: Option<String>,
    pub all_day: bool,
    pub calendar_name: String,
}

impl VEvent {
    /// The nine-key map v1 hands to every caller, with the two instants already written the way
    /// `_serialize_event` (`:723-730`) writes them. Fixed-width UTC strings sort in clock order,
    /// so `list_events`' sort on `dtstart` (`:503`) holds on the serialized form too.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut event = serde_json::Map::new();
        event.insert("uid".to_string(), Value::from(self.uid.clone()));
        event.insert("summary".to_string(), Value::from(self.summary.clone()));
        event.insert("dtstart".to_string(), Value::from(iso_utc(self.dtstart)));
        event.insert("dtend".to_string(), Value::from(iso_utc(self.dtend)));
        event.insert(
            "location".to_string(),
            match &self.location {
                Some(location) => Value::from(location.clone()),
                None => Value::Null,
            },
        );
        event.insert(
            "attendees".to_string(),
            Value::Array(
                self.attendees
                    .iter()
                    .map(|attendee| Value::from(attendee.clone()))
                    .collect(),
            ),
        );
        event.insert(
            "recurrence".to_string(),
            match &self.recurrence {
                Some(rule) => Value::from(rule.clone()),
                None => Value::Null,
            },
        );
        event.insert("all_day".to_string(), Value::from(self.all_day));
        event.insert(
            "calendar_name".to_string(),
            Value::from(self.calendar_name.clone()),
        );
        Value::Object(event)
    }
}

/// v1 `CaldavHandler.parse_event` (`:220-301`). One blob in, one event per `VEVENT` inside it.
///
/// v1 accepts two shapes from `date_search`: an `icalendar_instance` (a whole `VCALENDAR`) or a
/// bare `icalendar_component` it wraps in a calendar itself (`:224-232`). Both arrive here as the
/// text of the top-level component, whether that is a `VCALENDAR` with children or a lone
/// `VEVENT`.
pub fn parse_event(raw: &str, calendar_name: &str) -> Result<Vec<VEvent>, EventError> {
    let stream = read_calendar_stream(raw).map_err(EventError::Line)?;
    let mut events = Vec::new();
    for root in &stream.components {
        for component in root.walk() {
            if component.name != "VEVENT" {
                continue;
            }
            // v1 skips an event with no DTSTART rather than failing (`:238-240`).
            let Some(start) = component.property("DTSTART") else {
                continue;
            };
            let start = read_date(start)?;
            let dtend = match component.property("DTEND") {
                Some(end) => read_date(end)?.at,
                None => match component.property("DURATION") {
                    // A duration icalendar cannot type raises off `.dt` into v1's own `except`,
                    // which settles on `dtend = dtstart` (`:252-258`).
                    Some(length) => duration(length.value.trim())
                        .and_then(|span| start.at.checked_add(span).ok())
                        .unwrap_or(start.at),
                    None => start.at,
                },
            };
            events.push(VEvent {
                uid: text_of(component, "UID").unwrap_or_default(),
                summary: text_of(component, "SUMMARY").unwrap_or_else(|| "No title".to_string()),
                dtstart: start.at,
                dtend,
                location: text_of(component, "LOCATION"),
                attendees: attendees_of(component),
                recurrence: recurrence_of(component),
                all_day: start.all_day,
                calendar_name: calendar_name.to_string(),
            });
        }
    }
    Ok(events)
}

/// A date or date-time value, and whether it was the date-only form — which is how v1 decides
/// `all_day` (`:242-245`), and the only place that flag comes from.
struct Instant {
    at: Timestamp,
    all_day: bool,
}

/// v1 reads `prop.dt` through `_make_date_utc` (`:130-138`). icalendar's type check is strict:
/// only `YYYYMMDD` and `YYYYMMDDTHHMMSS[Z]` read; an offset, a dashed ISO string, or a
/// second-less time all raise, and v1's caller loses the event.
fn read_date(prop: &Property) -> Result<Instant, EventError> {
    let value = prop.value.trim();
    if value.len() == 8 && is_all_digits(value) {
        let day = civil_day(value).ok_or(EventError::BadDate)?;
        // A date carries its TZID into icalendar and is ignored there: v1's `_make_date_utc`
        // puts the bare midnight on the UTC clock whichever zone is named (`:135-136`).
        return Ok(Instant {
            at: utc(day.into()).ok_or(EventError::BadDate)?,
            all_day: true,
        });
    }
    let local = value.strip_suffix('Z').unwrap_or(value);
    let moment = civil_datetime(local).ok_or(EventError::BadDate)?;
    if let Some(zone) = prop.param("TZID").and_then(|values| values.first()) {
        // A named zone wins over the `Z` the value may also carry (`:…T090000Z` under
        // `TZID=Europe/Malta` is 09:00 in Malta). A zone the reader cannot resolve is dropped
        // without a word and the value read as floating, which lands on UTC.
        //
        // Divergence, deliberate: a civil time the zone's DST switch skips falls on the far side
        // of the gap here, where Python's `zoneinfo` keeps the pre-gap offset. Servers do not
        // emit skipped times, and jiff's shift is the one that stays on a real instant.
        if let Ok(zone) = tz::TimeZone::get(zone)
            && let Ok(zoned) = zone.to_zoned_datetime(moment)
        {
            return Ok(Instant {
                at: zoned.timestamp(),
                all_day: false,
            });
        }
    }
    Ok(Instant {
        at: utc(moment).ok_or(EventError::BadDate)?,
        all_day: false,
    })
}

/// `YYYYMMDD` as a civil day. Manual rather than `strptime` because jiff's `%Y` reads every
/// digit in front of it as the year, so the compact form RFC 5545 uses never lines up.
fn civil_day(value: &str) -> Option<civil::Date> {
    civil::Date::new(
        value.get(..4)?.parse().ok()?,
        value.get(4..6)?.parse().ok()?,
        value.get(6..8)?.parse().ok()?,
    )
    .ok()
}

/// `YYYYMMDDTHHMMSS` as a civil time. Out-of-range parts are no more readable here than
/// `icalendar` finds them: month 13 breaks the property, and v1 loses the event with it.
fn civil_datetime(value: &str) -> Option<civil::DateTime> {
    if value.len() != 15 || value.as_bytes().get(8) != Some(&b'T') {
        return None;
    }
    let day = civil_day(value)?;
    let time = civil::Time::new(
        value.get(9..11)?.parse().ok()?,
        value.get(11..13)?.parse().ok()?,
        value.get(13..15)?.parse().ok()?,
        0,
    )
    .ok()?;
    Some(civil::DateTime::from_parts(day, time))
}

fn utc(moment: civil::DateTime) -> Option<Timestamp> {
    tz::TimeZone::UTC
        .to_zoned_datetime(moment)
        .ok()
        .map(|zoned| zoned.timestamp())
}

/// RFC 5545 §3.3.6 as icalendar types it: an optional sign, `P`, whole weeks and days, then `T`
/// and hours, minutes and seconds. `P` alone is zero, a leading `+` is accepted, `1D` with no `P`
/// is not. Fractional seconds are outside RFC 5545 and outside this reader: icalendar accepts
/// them, and here they make the property unreadable, which is the path v1 already handles by
/// falling back to `dtstart`.
fn duration(value: &str) -> Option<SignedDuration> {
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1_i64, rest),
        None => (1_i64, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix('P')?;
    let (date_part, time_part) = match rest.split_once('T') {
        Some((date_part, time_part)) => (date_part, Some(time_part)),
        None => (rest, None),
    };
    let mut seconds = quantities(date_part, &DURATION_DATE_UNITS)?;
    if let Some(time_part) = time_part {
        seconds += quantities(time_part, &DURATION_TIME_UNITS)?;
    }
    Some(SignedDuration::new(sign * seconds, 0))
}

const DURATION_DATE_UNITS: [(char, i64); 2] = [('W', 604_800), ('D', 86_400)];
const DURATION_TIME_UNITS: [(char, i64); 3] = [('H', 3_600), ('M', 60), ('S', 1)];

/// Read the `123X` quantities out of one half of a duration: the units only ever in the order
/// they are listed here, each at most once, and nothing in the run that is not one of them.
fn quantities(run: &str, units: &[(char, i64)]) -> Option<i64> {
    let mut total = 0_i64;
    let mut rest = run;
    for &(unit, weight) in units {
        let Some(index) = rest.find(unit) else {
            continue;
        };
        let digits = &rest[..index];
        if digits.is_empty() || !is_all_digits(digits) {
            return None;
        }
        total += digits.parse::<i64>().ok()? * weight;
        rest = &rest[index + unit.len_utf8()..];
    }
    if rest.is_empty() { Some(total) } else { None }
}

fn is_all_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// v1 reads `UID`, `SUMMARY` and `LOCATION` with `str(prop)` (`:280-287`): the unescaped text of
/// a single property, and — when a blob repeats the property — `icalendar` hands back a list, so
/// `str()` gives its Python repr. That garbage string is what v1 stores, so it is what v2 stores.
fn text_of(component: &Component, name: &str) -> Option<String> {
    let found = component.properties(name);
    match found.len() {
        0 => None,
        1 => Some(ical_text(&found[0].value)),
        _ => Some(list_repr(
            &found
                .iter()
                .map(|property| ical_text(&property.value))
                .collect::<Vec<String>>(),
        )),
    }
}

fn list_repr(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|item| format!("'{}'", item.replace('\'', "\\'")))
            .collect::<Vec<String>>()
            .join(", ")
    )
}

/// `icalendar`'s `vText`: RFC 5545 §3.3.11's four escapes read back, an unknown escape kept with
/// its backslash, and no trimming — `SUMMARY: ` is one space, not none.
fn ical_text(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            text.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => text.push('\n'),
            Some(',') => text.push(','),
            Some(';') => text.push(';'),
            Some('\\') => text.push('\\'),
            Some(other) => {
                text.push('\\');
                text.push(other);
            }
            None => text.push('\\'),
        }
    }
    text
}

/// v1's `attendees` (`:271-278`): every `ATTENDEE`, one value or a list, each with a leading
/// `mailto:` taken off and nothing else touched — a bare `ATTENDEE:Dylan` stays as it is.
fn attendees_of(component: &Component) -> Vec<String> {
    component
        .properties("ATTENDEE")
        .iter()
        .map(|property| {
            property
                .value
                .strip_prefix("mailto:")
                .unwrap_or(&property.value)
                .to_string()
        })
        .collect()
}

/// v1's `recurrence` (`:280-286`): `to_ical()` on the one `RRULE`, and the bare `except` that
/// follows it. With two `RRULE`s icalendar returns a list, which has no `to_ical`, so the
/// `except` leaves the field unset — a duplicated rule is dropped, not merged.
fn recurrence_of(component: &Component) -> Option<String> {
    let found = component.properties("RRULE");
    if found.len() != 1 {
        return None;
    }
    Some(rule_text(&found[0].value))
}

/// `vRecur.from_ical` then `to_ical` (`recur.py:177-215`): parts upper-cased, a part with no
/// single `=` dropped (a trailing `;` costs nothing), a repeated part overwritten by the later
/// value at the position of the first, and the whole set re-emitted in canonical order with
/// integer parts normalised.
///
/// A part `icalendar` cannot type breaks the property, and a broken property's `to_ical()` is its
/// input with every `;` escaped — so an unreadable rule is handed on as text rather than dropped.
/// A weekday or month that `vWeekday`/`vMonth` would reject is the one check missing here; it
/// breaks the rule in icalendar and passes here.
fn rule_text(value: &str) -> String {
    match rule_parts(value) {
        Some(parts) => emit_rule(&parts),
        None => broken_rule(value),
    }
}

/// A property icalendar cannot type still answers `to_ical()`, and what it answers is its input
/// with every `;` escaped — the string v1 then hands on as `recurrence` (`:283`).
fn broken_rule(value: &str) -> String {
    value.replace(';', "\\;")
}

/// The parts in file order, upper-cased, deduplicated with the later value overwriting the
/// earlier at the earlier position, and integer parts normalised. `None` is a part `vInt` would
/// reject, or a `FREQ` outside `vFrequency`'s list.
fn rule_parts(value: &str) -> Option<Vec<(String, String)>> {
    let mut parts: Vec<(String, String)> = Vec::new();
    for pair in value.split(';') {
        if pair.matches('=').count() != 1 {
            continue;
        }
        let (name, values) = pair.split_once('=')?;
        let key = name.to_uppercase();
        let typed = if INTEGER_RULE_PARTS.contains(&key.as_str()) {
            let mut numbers = Vec::new();
            for item in values.split(',') {
                numbers.push(item.trim().parse::<i64>().ok()?.to_string());
            }
            numbers.join(",")
        } else if UPPERCASE_RULE_PARTS.contains(&key.as_str()) {
            values.to_uppercase()
        } else {
            values.to_string()
        };
        if key == "FREQ"
            && !typed
                .split(',')
                .all(|frequency| FREQUENCIES.contains(&frequency))
        {
            return None;
        }
        match parts.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = typed,
            None => parts.push((key, typed)),
        }
    }
    Some(parts)
}

/// The parts re-emitted in canonical order; `sort_by_key` is stable, so parts outside the list
/// keep the order they were seen in, after everything in it.
fn emit_rule(parts: &[(String, String)]) -> String {
    let mut ordered: Vec<&(String, String)> = parts.iter().collect();
    ordered.sort_by_key(|entry| rule_position(&entry.0));
    ordered
        .iter()
        .map(|(key, values)| format!("{key}={values}"))
        .collect::<Vec<String>>()
        .join(";")
}

/// Where a rule part sorts. Unknown parts go last, in the order they were seen, which is what
/// `sorted_items` does with a part outside `canonical_order`.
fn rule_position(key: &str) -> usize {
    CANONICAL_RULE_PARTS
        .iter()
        .position(|part| *part == key)
        .unwrap_or(CANONICAL_RULE_PARTS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(body: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u1\r\n{body}END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    fn one(body: &str) -> VEvent {
        let mut events = parse_event(&blob(body), "Personal").expect("parses");
        assert_eq!(events.len(), 1);
        events.remove(0)
    }

    fn start(body: &str) -> String {
        iso_utc(one(body).dtstart)
    }

    #[test]
    fn zulu_value_lands_on_the_utc_clock() {
        assert_eq!(
            start("DTSTART:20261210T090000Z\r\n"),
            "2026-12-10T09:00:00+00:00"
        );
        assert!(!one("DTSTART:20261210T090000Z\r\n").all_day);
    }

    #[test]
    fn date_only_value_is_all_day_at_midnight() {
        let event = one("DTSTART:20261210\r\n");
        assert!(event.all_day);
        assert_eq!(iso_utc(event.dtstart), "2026-12-10T00:00:00+00:00");
    }

    #[test]
    fn named_zone_beats_a_trailing_zulu() {
        assert_eq!(
            start("DTSTART;TZID=Europe/Malta:20261210T090000Z\r\n"),
            "2026-12-10T08:00:00+00:00"
        );
    }

    #[test]
    fn zone_crossings_are_applied() {
        assert_eq!(
            start("DTSTART;TZID=Europe/Malta:20260701T090000\r\n"),
            "2026-07-01T07:00:00+00:00"
        );
    }

    #[test]
    fn an_unresolvable_zone_is_read_as_utc_without_a_word() {
        assert_eq!(
            start("DTSTART;TZID=Not/AZone:20261210T090000\r\n"),
            "2026-12-10T09:00:00+00:00"
        );
    }

    #[test]
    fn a_floating_value_is_read_as_utc() {
        assert_eq!(
            start("DTSTART:20261210T090000\r\n"),
            "2026-12-10T09:00:00+00:00"
        );
    }

    #[test]
    fn only_the_two_rfc_forms_type() {
        for value in [
            "20261210T090000+0200",
            "2026-12-10T09:00:00Z",
            "20261210T0900Z",
        ] {
            assert_eq!(
                parse_event(&blob(&format!("DTSTART:{value}\r\n")), "x"),
                Err(EventError::BadDate),
                "{value} should not type"
            );
        }
    }

    #[test]
    fn a_duration_completes_the_end() {
        let event = one("DTSTART:20261210T090000Z\r\nDURATION:PT1H30M\r\n");
        assert_eq!(iso_utc(event.dtend), "2026-12-10T10:30:00+00:00");
        let event = one("DTSTART:20261210T090000Z\r\nDURATION:P2W\r\n");
        assert_eq!(iso_utc(event.dtend), "2026-12-24T09:00:00+00:00");
        let event = one("DTSTART:20261210T090000Z\r\nDURATION:-PT15M\r\n");
        assert_eq!(iso_utc(event.dtend), "2026-12-10T08:45:00+00:00");
    }

    #[test]
    fn an_unreadable_duration_falls_back_to_the_start() {
        let event = one("DTSTART:20261210T090000Z\r\nDURATION:notaduration\r\n");
        assert_eq!(event.dtend, event.dtstart);
    }

    #[test]
    fn a_date_only_end_is_kept_as_it_stands() {
        let event = one("DTSTART:20261210\r\nDTEND:20261211\r\n");
        assert_eq!(iso_utc(event.dtstart), "2026-12-10T00:00:00+00:00");
        assert_eq!(iso_utc(event.dtend), "2026-12-11T00:00:00+00:00");
    }

    #[test]
    fn duration_units_are_ordered_and_once_each() {
        assert_eq!(duration("PT1H30M").map(|span| span.as_secs()), Some(5400));
        assert_eq!(duration("P").map(|span| span.as_secs()), Some(0));
        assert_eq!(duration("+P1D").map(|span| span.as_secs()), Some(86_400));
        assert_eq!(duration("1D"), None);
        assert_eq!(duration("PT30M1H"), None);
        assert_eq!(duration("PT1M1M"), None);
        assert_eq!(duration("P1DT1H").map(|span| span.as_secs()), Some(90_000));
    }

    #[test]
    fn text_values_lose_their_ical_escapes() {
        assert_eq!(
            one("DTSTART:20261210T090000Z\r\nSUMMARY:a\\,b\\;c\\nd\\\\e\r\n").summary,
            "a,b;c\nd\\e"
        );
        assert_eq!(
            one("DTSTART:20261210T090000Z\r\nSUMMARY:a\\qb\r\n").summary,
            "a\\qb"
        );
        assert_eq!(
            one("DTSTART:20261210T090000Z\r\nSUMMARY: \r\n").summary,
            " "
        );
    }

    #[test]
    fn absent_text_takes_the_defaults_v1_writes() {
        let event = one("DTSTART:20261210T090000Z\r\n");
        assert_eq!(event.uid, "u1");
        assert_eq!(event.summary, "No title");
        assert_eq!(event.location, None);
        assert_eq!(event.recurrence, None);
        assert!(event.attendees.is_empty());
        assert_eq!(event.calendar_name, "Personal");
    }

    #[test]
    fn a_repeated_text_property_becomes_the_list_string_v1_stores() {
        let event = one("DTSTART:20261210T090000Z\r\nUID:u,2\r\n");
        assert_eq!(event.uid, "['u1', 'u,2']");
    }

    #[test]
    fn attendees_lose_only_the_mailto_prefix() {
        let event = one(
            "DTSTART:20261210T090000Z\r\nATTENDEE;CN=Dylan;RSVP=TRUE:mailto:a@x.com\r\nATTENDEE:mailto:b@x.com\r\nATTENDEE:Dylan\r\n",
        );
        assert_eq!(
            event.attendees,
            [
                "a@x.com".to_string(),
                "b@x.com".to_string(),
                "Dylan".to_string()
            ]
        );
    }

    #[test]
    fn a_rule_is_rewritten_in_canonical_order() {
        let event =
            one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1;INTERVAL=2\r\n");
        assert_eq!(
            event.recurrence.as_deref(),
            Some("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=-1")
        );
        let event = one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU\r\n");
        assert_eq!(event.recurrence.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO,TU"));
        let event = one("DTSTART:20261210T090000Z\r\nRRULE:freq=daily;count=+3;byday=mo\r\n");
        assert_eq!(
            event.recurrence.as_deref(),
            Some("FREQ=DAILY;COUNT=3;BYDAY=MO")
        );
        let event =
            one("DTSTART:20261210T090000Z\r\nRRULE:X-FOO=1;FREQ=DAILY;WKST=MO;RSCALE=g\r\n");
        assert_eq!(
            event.recurrence.as_deref(),
            Some("RSCALE=g;FREQ=DAILY;WKST=MO;X-FOO=1")
        );
        let event =
            one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=DAILY;COUNT=3;COUNT=4;BYMONTH=11;\r\n");
        assert_eq!(
            event.recurrence.as_deref(),
            Some("FREQ=DAILY;COUNT=4;BYMONTH=11")
        );
    }

    #[test]
    fn an_untypable_rule_is_handed_back_with_its_semicolons_escaped() {
        let event = one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=DAILY;COUNT=abc\r\n");
        assert_eq!(event.recurrence.as_deref(), Some("FREQ=DAILY\\;COUNT=abc"));
        let event = one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=BADFREQ\r\n");
        assert_eq!(event.recurrence.as_deref(), Some("FREQ=BADFREQ"));
    }

    #[test]
    fn a_duplicated_rule_is_dropped_whole() {
        let event = one("DTSTART:20261210T090000Z\r\nRRULE:FREQ=DAILY\r\nRRULE:FREQ=WEEKLY\r\n");
        assert_eq!(event.recurrence, None);
    }

    #[test]
    fn an_event_without_a_start_is_skipped_not_failed() {
        let events = parse_event(&blob("SUMMARY:no start\r\n"), "x").expect("parses");
        assert!(events.is_empty());
    }

    #[test]
    fn every_vevent_in_the_blob_is_read_in_file_order() {
        let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261210T090000Z\r\nSUMMARY:first\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTART:20261211T090000Z\r\nSUMMARY:second\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_event(raw, "Work").expect("parses");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].summary, "first");
        assert_eq!(events[1].uid, "b");
        assert_eq!(events[1].calendar_name, "Work");
    }

    #[test]
    fn a_bare_vevent_reads_as_one_event() {
        let raw = "BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261210T090000Z\r\nEND:VEVENT\r\n";
        let events = parse_event(raw, "x").expect("parses");
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn the_map_carries_the_nine_keys_v1_hands_on() {
        let event = one(
            "DTSTART:20261210T090000Z\r\nDTEND:20261210T100000Z\r\nSUMMARY:K1 weigh-in\r\nLOCATION:Gym\r\n",
        );
        let value = event.to_value();
        let map = value.as_object().expect("object");
        assert_eq!(map.len(), 9);
        assert_eq!(map["dtstart"], Value::from("2026-12-10T09:00:00+00:00"));
        assert_eq!(map["summary"], Value::from("K1 weigh-in"));
        assert_eq!(map["location"], Value::from("Gym"));
        assert_eq!(map["recurrence"], Value::Null);
        assert_eq!(map["attendees"], Value::Array(Vec::new()));
        assert_eq!(map["all_day"], Value::from(false));
    }

    #[test]
    fn iso_writes_what_pythons_isoformat_writes() {
        let event = one("DTSTART:20261210T090000Z\r\n");
        assert_eq!(iso_utc(event.dtstart), "2026-12-10T09:00:00+00:00");
        assert_eq!(
            iso_utc(
                event
                    .dtstart
                    .checked_add(SignedDuration::new(1, 0))
                    .unwrap()
            ),
            "2026-12-10T09:00:01+00:00"
        );
    }
}
