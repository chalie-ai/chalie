//! Locale Service — the single chokepoint for ALL localisation in Chalie.
//!
//! Ported from v1 `backend/services/locale_service.py` (249 ln) and
//! `backend/services/time_utils.py` (42 ln).
//!
//! Rules, carried over verbatim from v1's docstring and enforced by review:
//! - ALL dates/times stored in the DB MUST pass through this service and be UTC.
//! - ALL dates/times shown to users or used in triggers MUST pass through this
//!   service and be converted to the user's local timezone.
//! - ALL locale-sensitive values (currency, language, location) MUST be read
//!   from this service — never directly from telemetry, settings, or env.
//!
//! The backing store is the telemetry snapshot (`storage/app/telemetry.json`,
//! written by `services::client_context` from the client heartbeat). This
//! module is the exclusive read interface for locale fields: nothing outside
//! this directory reads the snapshot, and nothing outside it may decide a
//! timezone. D17: the database always holds UTC; the person and the agent
//! always see local, in the zone the telemetry heartbeat carried; UTC is the
//! fallback only until the first heartbeat arrives.
//!
//! The trait is the surface; [`AppLocale`] is the implementation that reads the
//! snapshot. Every method except [`Locale::locale_fields`] is a default body on
//! the trait, so a test double or a per-channel override supplies the one read
//! and inherits the whole surface — the child calls the parent and appends its
//! delta, per `rust/plan/code-style.md`.
//!
//! # Probes — v1's behaviour, measured, not assumed
//!
//! Each row is `python3` against v1's own modules with
//! `TelemetryService._cache` stubbed (scripts at `/tmp/locale-probe/`), and the
//! value v1 printed. These values, quirks included, are the spec the tests
//! below assert.
//!
//! 1. No heartbeat at all (`_cache = None`, no file):
//!    `read_locale_fields()` → `{}`; `get_timezone_name()` → `'UTC'`;
//!    `get_locale()` → `'en-US'`; `get_language()` → `'en'`;
//!    `get_currency()` → `'USD'`; `get_timezone_abbreviation()` → `None`;
//!    `get_location()` → `{'lat': None, 'lon': None, 'name': None}`.
//! 2. Snapshot `timezone='Europe/Malta'`, `fixed = 2026-12-10 10:00 UTC`:
//!    `get_timezone_abbreviation()` → `'CET'`;
//!    `format_date(fixed, for_ui=True)` → `'2026-12-10 11:00'`, and with
//!    `for_ui=False` → `'2026-12-10 10:00'`;
//!    `format_date(fixed, "%d %b %H:%M", True)` → `'10 Dec 11:00'`, with
//!    `False` → `'10 Dec 10:00'`.
//! 3. Unknown zone `timezone='Mars/Ohel'`: `get_timezone()` falls back to UTC,
//!    `get_timezone_name()` → `'Mars/Ohel'` (the name is reported as stored,
//!    not as resolved), `get_timezone_abbreviation()` → `'UTC'`. Empty-string
//!    zone: every clock field UTC, abbreviation `'UTC'`.
//! 4. Zones whose abbreviation is not all letters report the IANA key instead:
//!    `Asia/Qyzylorda` `'QYZ5'`→ probe printed `'+05'` → `'Asia/Qyzylorda'`;
//!    `Australia/Lord_Howe` → `'+11'` → `'Australia/Lord_Howe'`;
//!    `Pacific/Chatham` → `'+1345'` → `'Pacific/Chatham'`;
//!    `Antarctica/Troll` → `'+00'` → `'Antarctica/Troll'`;
//!    `Europe/Dublin` → `'GMT'` (letters, so kept).
//! 5. `format_date(None)` → `None`; `format_date('')` → `None`;
//!    `format_date('garbage')` → `None`; `format_date(123)` → `None`;
//!    `format_date(datetime(1, 1, 1))` → `None` — the `dt.year <= 1` guard is
//!    what turns `time_utils.PARSE_SENTINEL` into `None`, and it is applied to
//!    the UTC year BEFORE any timezone conversion.
//! 6. `parse_utc('garbage')` → the sentinel itself,
//!    `datetime(1, 1, 1, 0, 0, tzinfo=utc)`; and
//!    `to_local('garbage')` with Malta → `datetime(1, 1, 1, 0, 58, 4, tzinfo=ZoneInfo('Europe/Malta'))`
//!    — the sentinel converted into the user's zone, on the zone's Local Mean
//!    Time of `+00:58:04`. `format_date` of that value is still `None`.
//! 7. `parse_local` in `Europe/Malta`, DST gap (02:00→03:00 on 2026-03-29):
//!    `'2026-03-29 02:30:00'` → `2026-03-29T01:30:00Z`, and `to_local` of that
//!    → `2026-03-29 03:30+02:00` — the pre-transition offset applied to a
//!    non-existent wall clock, which is the same instant a compatible
//!    resolution lands on. Fold (03:00→02:00 on 2026-10-25):
//!    `'2026-10-25 02:30:00'` → `2026-10-25T00:30:00Z` — the FIRST repetition,
//!    i.e. still on summer time. `'2026-07-15'` (a bare date) →
//!    `2026-07-14T22:00:00Z`, i.e. midnight local, the day before in UTC.
//!    `parse_local('garbage')` → raises `ValueError: Invalid isoformat string`.
//! 8. `calculate_interval('2026-03-28 01:00:00', 'day', 1)` in Malta → utc
//!    `2026-03-29 01:00+00:00`, local `2026-03-29 03:00+02:00`: the interval is
//!    absolute arithmetic on the instant, so a day across the spring change is
//!    24 hours and the local clock jumps. `interval_type` of `'week'`,
//!    `'days'`, `''` or unknown → `ValueError: Unknown interval_type: ...`.
//! 9. Snapshot `location_name='Sliema, Malta, EU'` → city `'Sliema'`,
//!    country `'Malta, EU'` (one split, at the FIRST comma).

use std::sync::{Arc, OnceLock};

use laravel::time::{Span, Timestamp, ToSpan, ZonedDateTime, tz};

use crate::agent::review_window::LocalTime;
use crate::services::client_context::{Location, Telemetry};

/// v1 `CHAT_TIMESTAMP_FMT` (`locale_service.py:127`) — the chat stamp.
pub const CHAT_TIMESTAMP_FMT: &str = "%d %b %H:%M";

/// v1 `format_date`'s own default format (`locale_service.py:133`).
pub const DEFAULT_DATE_FMT: &str = "%Y-%m-%d %H:%M";

/// v1 `time_utils.PARSE_SENTINEL` — `datetime.min` with UTC tzinfo. It is a
/// real instant here, so `parse_utc` can return it exactly as v1 does, and the
/// `dt.year <= 1` guard below is what turns it into `None`.
pub const PARSE_SENTINEL: Timestamp = Timestamp::constant(-62_135_596_800, 0);

/// The first instant whose UTC year is 2. v1's guard is
/// `if dt.year <= 1: return None`, applied after `parse_utc` (so on the UTC
/// year) and before any conversion to the user's zone.
const YEAR_TWO: Timestamp = Timestamp::constant(-62_104_060_800, 0);

/// The four locale fields plus the two location fields and the label, i.e.
/// v1 `read_locale_fields()`'s dict. v1 drops keys whose value is `None`, so
/// every field here is an `Option` and the whole struct is `None` when no
/// heartbeat has arrived at all (v1's empty dict).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocaleFields {
    pub timezone: Option<String>,
    pub locale: Option<String>,
    pub language: Option<String>,
    pub currency: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: Option<String>,
}

/// v1 `get_timezone()`'s pair: the zone to convert with, and the name v1 would
/// report for it. v1 returns a `ZoneInfo`, whose `.key` is the name of the zone
/// that was RESOLVED — so an unknown name resolves to UTC and the abbreviation
/// fallback reports `'UTC'`, while `get_timezone_name()` still reports the name
/// as stored. jiff's `TimeZone` carries no name, so the pair is carried here.
#[derive(Debug, Clone)]
pub struct Zone {
    pub zone: tz::TimeZone,
    pub name: String,
}

/// The surface v1's `locale_service` module offers. Everything but
/// [`Locale::locale_fields`] is a default body, so an implementation supplies
/// one read and inherits the rest.
pub trait Locale: Send + Sync {
    /// v1 `read_locale_fields()`. `None` is v1's `{}` — no heartbeat yet.
    fn locale_fields(&self) -> Option<LocaleFields>;

    /// v1 `get_timezone()`: the zone to render in, UTC when nothing usable is
    /// stored. The returned name is v1's `ZoneInfo.key` for that same zone.
    fn timezone(&self) -> Zone {
        let stored = self
            .locale_fields()
            .and_then(|fields| fields.timezone)
            .unwrap_or_default();
        resolve_zone(&stored)
    }

    /// v1 `get_timezone_name()`: the name AS STORED, `UTC` when none is. Not
    /// the resolved zone — an unreadable name is reported unchanged.
    fn timezone_name(&self) -> String {
        self.locale_fields()
            .and_then(|fields| fields.timezone)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "UTC".to_string())
    }

    /// v1 `get_timezone_abbreviation()`: `CET`, not `+01:00`, so DST follows
    /// the zone. `None` before the first heartbeat. A zone whose abbreviation
    /// is only an offset reports the IANA key instead.
    fn timezone_abbreviation(&self) -> Option<String> {
        self.abbreviation_at(utc_now())
    }

    /// The same rule measured at a chosen instant. v1 calls `utc_now()` inline
    /// inside `get_timezone_abbreviation`, which leaves the probe values for
    /// CET/CEST and for the numeric-abbreviation zones untestable against a wall
    /// clock, so the instant is a parameter here and
    /// [`Locale::timezone_abbreviation`] passes the real one. Nothing else about
    /// the rule changes.
    fn abbreviation_at(&self, at: Timestamp) -> Option<String> {
        let fields = self.locale_fields()?;
        fields.timezone.as_ref()?;
        let zone = self.timezone();
        let abbreviation = at
            .to_zoned_datetime(zone.zone.clone())
            .strftime("%Z")
            .to_string();
        if !abbreviation.is_empty() && abbreviation.chars().all(char::is_alphabetic) {
            return Some(abbreviation);
        }
        Some(zone.name)
    }

    /// v1 `get_locale()`, `en-US` when unavailable.
    fn locale_tag(&self) -> String {
        self.locale_fields()
            .and_then(|fields| fields.locale)
            .filter(|tag| !tag.trim().is_empty())
            .unwrap_or_else(|| "en-US".to_string())
    }

    /// v1 `get_language()`, `en` when unavailable.
    fn language(&self) -> String {
        self.locale_fields()
            .and_then(|fields| fields.language)
            .filter(|language| !language.trim().is_empty())
            .unwrap_or_else(|| "en".to_string())
    }

    /// v1 `get_currency()`, `USD` when unavailable.
    fn currency(&self) -> String {
        self.locale_fields()
            .and_then(|fields| fields.currency)
            .filter(|currency| !currency.trim().is_empty())
            .unwrap_or_else(|| "USD".to_string())
    }

    /// v1 `get_location()`: `{lat, lon, name}`, any of which may be empty.
    fn location(&self) -> Location {
        let Some(fields) = self.locale_fields() else {
            return Location::default();
        };
        Location {
            lat: fields.lat,
            lon: fields.lon,
            name: fields.location_name.unwrap_or_default(),
        }
    }

    /// v1 `utc_now().astimezone(get_timezone())`.
    fn local_now(&self) -> ZonedDateTime {
        utc_now().to_zoned_datetime(self.timezone().zone)
    }

    /// v1 `format_date(dt, fmt, for_ui)` when the value is already an instant.
    /// The `dt.year <= 1` guard comes first — it is what turns v1's
    /// `PARSE_SENTINEL` into `None` — and it reads the UTC year, before any
    /// conversion, exactly where v1 applies it.
    fn format_at(&self, moment: Timestamp, fmt: &str, for_ui: bool) -> Option<String> {
        if moment < YEAR_TWO {
            return None;
        }
        let zone = if for_ui {
            self.timezone().zone
        } else {
            tz::TimeZone::UTC
        };
        Some(moment.to_zoned_datetime(zone).strftime(fmt).to_string())
    }

    /// v1 `format_date(dt, fmt, for_ui)` when the value is the stored text — the
    /// shape every database read hands over. `None` is v1's `dt is None`;
    /// unparseable text is v1's sentinel, which the year guard then rejects.
    fn format_date(&self, value: Option<&str>, fmt: &str, for_ui: bool) -> Option<String> {
        self.format_at(parse_utc(value?), fmt, for_ui)
    }

    /// v1 `to_local(dt)` for an instant: the UTC value rendered in the user's
    /// zone, whatever the snapshot says that zone is.
    fn to_local(&self, moment: Timestamp) -> ZonedDateTime {
        moment.to_zoned_datetime(self.timezone().zone)
    }

    /// v1 `to_local(dt)` for stored text — the parent, fed by `parse_utc`.
    fn to_local_text(&self, value: &str) -> ZonedDateTime {
        self.to_local(parse_utc(value))
    }

    /// v1 `parse_local(dt)`: a naive wall-clock reading is taken in the USER's
    /// zone and handed back as UTC; an offset-aware value is converted as-is.
    /// `None` is v1's `ValueError: Invalid isoformat string` — the callers that
    /// had to survive it (the scheduler endpoints) answer a 4xx, so the closed
    /// `Option` is the shape they already use.
    fn parse_local(&self, value: &str) -> Option<Timestamp> {
        let text = value.trim().replace(' ', "T");
        if let Ok(moment) = text.parse::<Timestamp>() {
            return Some(moment);
        }
        let zone = self.timezone().zone;
        if let Ok(wall) = text.parse::<laravel::time::civil::DateTime>() {
            return zone.to_timestamp(wall).ok();
        }
        let day = text.parse::<laravel::time::civil::Date>().ok()?;
        zone.to_timestamp(laravel::time::civil::DateTime::from(day))
            .ok()
    }

    /// v1 `calculate_interval(date_time, interval_type, interval)`, returning
    /// `(utc, local)` as v1 does. `None` is v1's `ValueError: Unknown
    /// interval_type` for anything but `day`/`hour`/`minute`, or the arithmetic
    /// running off the end of the calendar.
    fn calculate_interval(
        &self,
        value: &str,
        interval_type: &str,
        interval: i64,
    ) -> Option<(Timestamp, ZonedDateTime)> {
        let step = Interval::parse(interval_type)?;
        // Absolute arithmetic, exactly as v1's `timedelta` does it: a day is 24
        // hours whatever the local clock does in between (probe 8).
        let base = parse_utc(value);
        let span = step.span(interval)?;
        let next_utc = base.checked_add(span).ok()?;
        Some((next_utc, self.to_local(next_utc)))
    }

    /// v1 `turn_serializer_service.py:96` — the chat stamp,
    /// `format_date(created_at, CHAT_TIMESTAMP_FMT, for_ui=True)`.
    fn chat_timestamp(&self, created_at: &str) -> Option<String> {
        self.format_date(Some(created_at), CHAT_TIMESTAMP_FMT, true)
    }

    /// v1 `PromptService.locale_line()` (`prompt_service.py:168-186`), measured
    /// at the current instant.
    fn locale_line(&self) -> String {
        self.locale_line_at(utc_now())
    }

    /// The same line at a chosen instant — the seam that makes the line
    /// testable against the probe values instead of against the wall clock.
    fn locale_line_at(&self, at: Timestamp) -> String {
        let fields = self.locale_fields();
        let mut clauses: Vec<String> = Vec::new();
        if let Some(name) = fields
            .as_ref()
            .and_then(|fields| fields.location_name.as_ref())
            .filter(|name| !name.is_empty())
        {
            clauses.push(format!("User is currently in {name}."));
        }
        if let Some(abbreviation) = self.abbreviation_at(at) {
            clauses.push(format!("The timezone is {abbreviation}."));
        }
        let language = fields
            .as_ref()
            .and_then(|fields| fields.language.as_ref())
            .filter(|language| !language.is_empty());
        let currency = fields
            .as_ref()
            .and_then(|fields| fields.currency.as_ref())
            .filter(|currency| !currency.is_empty());
        match (language, currency) {
            (Some(language), Some(currency)) => clauses.push(format!(
                "They prefer {language} and use the currency {currency}."
            )),
            (Some(language), None) => clauses.push(format!("They prefer {language}.")),
            (None, Some(currency)) => clauses.push(format!("They use the currency {currency}.")),
            (None, None) => {}
        }
        if clauses.is_empty() {
            return String::new();
        }
        format!(
            "{} Use this information to better tailor your response.",
            clauses.join(" ")
        )
    }
}

/// v1 `calculate_interval`'s `deltas` dict: the closed set of units v1 accepts,
/// and what each one means as absolute time. Anything else is v1's `ValueError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interval {
    Day,
    Hour,
    Minute,
}

impl Interval {
    /// The three names v1's dict has — `'day'`, `'hour'`, `'minute'`.
    pub fn parse(interval_type: &str) -> Option<Interval> {
        match interval_type {
            "day" => Some(Interval::Day),
            "hour" => Some(Interval::Hour),
            "minute" => Some(Interval::Minute),
            _ => None,
        }
    }

    /// As a jiff `Span` of time units only: `Timestamp` arithmetic refuses a
    /// span carrying day-or-larger calendar units, and v1's `timedelta(days=n)`
    /// is `n * 24` hours of absolute time anyway.
    fn span(self, interval: i64) -> Option<Span> {
        match self {
            Interval::Day => interval.checked_mul(24).map(|hours| hours.hours()),
            Interval::Hour => Some(interval.hours()),
            Interval::Minute => Some(interval.minutes()),
        }
    }
}

/// The implementation that reads the snapshot — the process-wide one.
pub struct AppLocale {
    telemetry: &'static Telemetry,
}

impl AppLocale {
    pub fn shared() -> &'static AppLocale {
        static LOCALE: OnceLock<AppLocale> = OnceLock::new();
        LOCALE.get_or_init(|| AppLocale {
            telemetry: Telemetry::shared(),
        })
    }
}

impl Locale for AppLocale {
    /// The one read. v1's `read_locale_fields()` builds a dict out of
    /// `TelemetryService.read()`; here the same four clock fields and the
    /// coordinates come off the snapshot, and there is no snapshot at all until
    /// a heartbeat has been written.
    fn locale_fields(&self) -> Option<LocaleFields> {
        let cached = self.telemetry.read();
        if !cached.seen {
            return None;
        }
        let snapshot = cached.snapshot;
        Some(LocaleFields {
            timezone: Some(snapshot.timezone),
            locale: Some(snapshot.locale),
            language: Some(snapshot.language),
            currency: Some(snapshot.currency),
            lat: snapshot.lat,
            lon: snapshot.lon,
            location_name: Some(snapshot.location_name),
        })
    }
}

/// The registry shape callers want when they hold the locale across a turn:
/// one `Arc<dyn Locale>`, so a caller can be handed a test double or a
/// per-channel override without changing its type.
pub fn shared_locale() -> Arc<dyn Locale> {
    Arc::clone(LOCALE_REGISTRY.get_or_init(|| {
        Arc::new(AppLocale {
            telemetry: Telemetry::shared(),
        })
    }))
}

static LOCALE_REGISTRY: OnceLock<Arc<dyn Locale>> = OnceLock::new();

/// `agent::review_window::LocalTime` had no implementor — its own comment said
/// a later wave would supply one. That wave is this service: rendering a stored
/// stamp in the person's zone is `format_date(…, for_ui=True)`, which is what
/// v1's `TimeFormatterService.local` was (`time_formatter_service.py:63-84`,
/// deferred as its own module — its `local` half is here, its `duration`/`ago`
/// halves are not).
///
/// Blanket over [`Locale`] rather than over [`AppLocale`], so a caller holding
/// `shared_locale()` can hand `&*shared_locale()` straight to
/// [`ReviewWindowAbility::ts`](crate::agent::review_window::ReviewWindowAbility) —
/// and a test double or a per-channel locale satisfies the seam by inheriting it,
/// with no second impl. Coherence: nothing else in this crate may `impl
/// LocalTime` for a type that also implements `Locale`.
impl<L: Locale + ?Sized> LocalTime for L {
    fn local(&self, created_at: &str, format: &str) -> Option<String> {
        self.format_date(Some(created_at), format, true)
    }
}

/// v1 `time_utils.utc_now()` — the current instant, always UTC.
///
/// `laravel::now()` is the framework's test-aware clock, but it `Context::expects`
/// and panics outside a booted application, and v1's getter is callable anywhere.
/// The instant therefore comes from the framework's own time type, exactly as
/// `src/vault.rs:496` takes it for the same reason. Anything running inside a
/// request that wants a clock a test can move passes `laravel::now().timestamp()`
/// into the `*_at` methods — [`Locale::format_at`], [`Locale::abbreviation_at`],
/// [`Locale::locale_line_at`] — which is why those take an instant at all.
pub fn utc_now() -> Timestamp {
    Timestamp::now()
}

/// v1 `time_utils.parse_utc`, quirk and all: it never raises, and an
/// unparseable input comes back as [`PARSE_SENTINEL`] rather than as an error.
/// It normalises the SQLite `"YYYY-MM-DD HH:MM:SS"` shape, tries an
/// offset-aware instant, then a naive civil datetime or date read as UTC.
pub fn parse_utc(value: &str) -> Timestamp {
    match parse_utc_opt(value) {
        Some(moment) => moment,
        None => PARSE_SENTINEL,
    }
}

/// [`parse_utc`] without the sentinel folded in.
pub fn parse_utc_opt(value: &str) -> Option<Timestamp> {
    let normalized = value.trim().replace(' ', "T").replace('Z', "+00:00");
    if let Ok(moment) = normalized.parse::<Timestamp>() {
        return Some(moment);
    }
    if let Ok(wall) = normalized.parse::<laravel::time::civil::DateTime>() {
        return wall
            .to_zoned_datetime(tz::TimeZone::UTC)
            .ok()
            .map(|zdt| zdt.timestamp());
    }
    let day = normalized.parse::<laravel::time::civil::Date>().ok()?;
    day.to_zoned_datetime(tz::TimeZone::UTC)
        .ok()
        .map(|zdt| zdt.timestamp())
}

/// v1's `get_timezone()` resolution as a pair (see [`Zone`]): the name is
/// tried as an IANA zone, and anything unusable — empty, malformed, unknown —
/// falls back to UTC and says so, which is v1's
/// `logger.debug("[LOCALE] Invalid timezone '%s', falling back to UTC", ...)`.
fn resolve_zone(stored: &str) -> Zone {
    let trimmed = stored.trim();

    match tz::TimeZone::get(trimmed) {
        // The guard is not decorative: v1 skips the lookup entirely when the
        // heartbeat carried no timezone, so an empty name must never reach a
        // zone even if a future jiff decided `""` resolves.
        Ok(zone) if !trimmed.is_empty() => Zone {
            zone,
            name: trimmed.to_string(),
        },
        _ => Zone {
            zone: tz::TimeZone::UTC,
            name: "UTC".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_1_no_heartbeat_yet() {
        // v1, with no snapshot: name UTC, locale en-US, language en,
        // currency USD, abbreviation None, location all-None.
        struct Silent;
        impl Locale for Silent {
            fn locale_fields(&self) -> Option<LocaleFields> {
                None
            }
        }
        let silent = Silent;
        assert_eq!(silent.timezone_name(), "UTC");
        assert_eq!(silent.locale_tag(), "en-US");
        assert_eq!(silent.language(), "en");
        assert_eq!(silent.currency(), "USD");
        assert_eq!(silent.timezone_abbreviation(), None);
        assert_eq!(silent.location(), Location::default());
        assert_eq!(silent.locale_line_at(fixed()), "");
    }

    /// A snapshot standing in for one heartbeat, so a test can ask the real
    /// surface about a zone without touching the process-wide store.
    #[derive(Clone)]
    struct Fixed {
        timezone: Option<String>,
        language: Option<String>,
        currency: Option<String>,
        location_name: Option<String>,
    }

    impl Locale for Fixed {
        fn locale_fields(&self) -> Option<LocaleFields> {
            Some(LocaleFields {
                timezone: self.timezone.clone(),
                locale: Some("en-MT".to_string()),
                language: self.language.clone(),
                currency: self.currency.clone(),
                lat: Some(35.8977),
                lon: Some(14.5125),
                location_name: self.location_name.clone(),
            })
        }
    }

    fn malta() -> Fixed {
        Fixed {
            timezone: Some("Europe/Malta".to_string()),
            language: Some("en-GB".to_string()),
            currency: Some("EUR".to_string()),
            location_name: Some("Sliema, Malta".to_string()),
        }
    }

    /// Probe 2's `fixed`: 2026-12-10 10:00 UTC — winter, Malta on +01:00.
    fn fixed() -> Timestamp {
        Timestamp::from_second(1_796_896_800).expect("2026-12-10T10:00:00Z")
    }

    fn stamp(text: &str) -> Timestamp {
        parse_utc_opt(text).expect("parseable")
    }

    fn in_utc(moment: Timestamp) -> String {
        moment
            .to_zoned_datetime(tz::TimeZone::UTC)
            .strftime("%Y-%m-%dT%H:%M:%SZ")
            .to_string()
    }

    #[test]
    fn probe_2_malta_winter() {
        let malta = malta();
        assert_eq!(malta.timezone_name(), "Europe/Malta");
        assert_eq!(malta.abbreviation_at(fixed()).as_deref(), Some("CET"));
        assert_eq!(
            malta.format_at(fixed(), DEFAULT_DATE_FMT, true).as_deref(),
            Some("2026-12-10 11:00")
        );
        assert_eq!(
            malta.format_at(fixed(), DEFAULT_DATE_FMT, false).as_deref(),
            Some("2026-12-10 10:00")
        );
        assert_eq!(
            malta
                .format_at(fixed(), CHAT_TIMESTAMP_FMT, true)
                .as_deref(),
            Some("10 Dec 11:00")
        );
        assert_eq!(
            malta
                .format_at(fixed(), CHAT_TIMESTAMP_FMT, false)
                .as_deref(),
            Some("10 Dec 10:00")
        );
        assert_eq!(
            malta.chat_timestamp("2026-12-10 10:00:00").as_deref(),
            Some("10 Dec 11:00")
        );
        assert_eq!(
            malta
                .to_local_text("2026-12-10 10:00:00")
                .strftime("%Y-%m-%d %H:%M:%S%z")
                .to_string(),
            "2026-12-10 11:00:00+0100"
        );
        assert_eq!(malta.locale_tag(), "en-MT");
        assert_eq!(malta.location().name, "Sliema, Malta");
    }

    #[test]
    fn probe_3_unknown_and_empty_zone_names() {
        // v1: an unusable name falls back to UTC for converting, but the name
        // is still reported exactly as it was stored.
        let broken = Fixed {
            timezone: Some("Mars/Ohel".to_string()),
            ..malta()
        };
        assert_eq!(broken.timezone_name(), "Mars/Ohel");
        assert_eq!(broken.timezone().name, "UTC");
        assert_eq!(broken.abbreviation_at(fixed()).as_deref(), Some("UTC"));
        assert_eq!(
            broken.format_at(fixed(), DEFAULT_DATE_FMT, true).as_deref(),
            Some("2026-12-10 10:00")
        );

        let blank = Fixed {
            timezone: Some(String::new()),
            ..malta()
        };
        assert_eq!(blank.timezone_name(), "UTC");
        assert_eq!(blank.abbreviation_at(fixed()).as_deref(), Some("UTC"));
    }

    #[test]
    fn probe_4_numeric_abbreviations_report_the_iana_key() {
        for (zone, expected) in [
            ("Asia/Qyzylorda", "Asia/Qyzylorda"),
            ("Australia/Lord_Howe", "Australia/Lord_Howe"),
            ("Pacific/Chatham", "Pacific/Chatham"),
            ("Antarctica/Troll", "Antarctica/Troll"),
            ("Europe/Dublin", "GMT"),
        ] {
            let holder = Fixed {
                timezone: Some(zone.to_string()),
                ..malta()
            };
            assert_eq!(
                holder.abbreviation_at(fixed()).as_deref(),
                Some(expected),
                "{zone}"
            );
        }
    }

    #[test]
    fn probe_5_format_date_rejects_nothing_and_garbage() {
        let malta = malta();
        assert_eq!(malta.format_date(None, DEFAULT_DATE_FMT, true), None);
        assert_eq!(
            malta.format_date(Some(""), DEFAULT_DATE_FMT, true),
            None,
            "blank text parses to v1's sentinel, which the year guard rejects"
        );
        assert_eq!(
            malta.format_date(Some("garbage"), DEFAULT_DATE_FMT, true),
            None
        );
        assert_eq!(
            malta.format_at(PARSE_SENTINEL, DEFAULT_DATE_FMT, true),
            None
        );
        assert_eq!(
            malta.format_date(Some("2026-12-10 10:00:00"), DEFAULT_DATE_FMT, true),
            Some("2026-12-10 11:00".to_string())
        );
    }

    #[test]
    fn probe_6_parse_utc_never_raises() {
        assert_eq!(parse_utc("garbage"), PARSE_SENTINEL);
        // v1 renders the sentinel in the user's zone at the zone's Local Mean
        // Time, +00:58:04 for Malta.
        assert_eq!(
            malta()
                .to_local_text("garbage")
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string(),
            "0001-01-01 00:58:04"
        );
        // The SQLite shape and the ISO shape read identically.
        assert_eq!(
            parse_utc_opt("2026-12-10 10:00:00"),
            parse_utc_opt("2026-12-10T10:00:00Z")
        );
        assert_eq!(
            parse_utc_opt("2026-12-10T12:00:00+02:00"),
            parse_utc_opt("2026-12-10T10:00:00Z")
        );
    }

    #[test]
    fn probe_7_parse_local_gap_fold_and_bare_date() {
        let malta = malta();
        assert_eq!(
            in_utc(malta.parse_local("2026-03-29 02:30:00").expect("gap")),
            "2026-03-29T01:30:00Z"
        );
        assert_eq!(
            malta
                .to_local(malta.parse_local("2026-03-29 02:30:00").expect("gap"))
                .strftime("%Y-%m-%d %H:%M%z")
                .to_string(),
            "2026-03-29 03:30+0200"
        );
        assert_eq!(
            in_utc(malta.parse_local("2026-10-25 02:30:00").expect("fold")),
            "2026-10-25T00:30:00Z"
        );
        assert_eq!(
            in_utc(malta.parse_local("2026-07-15").expect("date")),
            "2026-07-14T22:00:00Z"
        );
        assert_eq!(
            in_utc(
                malta
                    .parse_local("2026-07-15T08:00:00+00:00")
                    .expect("aware")
            ),
            "2026-07-15T08:00:00Z"
        );
        assert_eq!(malta.parse_local("garbage"), None);
    }

    #[test]
    fn probe_8_calculate_interval_is_absolute() {
        let malta = malta();
        let (utc, local) = malta
            .calculate_interval("2026-03-28 01:00:00", "day", 1)
            .expect("a day");
        assert_eq!(
            utc.to_zoned_datetime(tz::TimeZone::UTC)
                .strftime("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-03-29 01:00"
        );
        assert_eq!(
            local.strftime("%Y-%m-%d %H:%M").to_string(),
            "2026-03-29 03:00",
            "24 hours, and the local clock jumps with the spring change"
        );
        assert_eq!(
            malta
                .calculate_interval("2026-03-28", "hour", 2)
                .map(|pair| pair.0),
            Some(stamp("2026-03-28 02:00:00"))
        );
        assert_eq!(
            malta
                .calculate_interval("2026-03-28", "minute", -30)
                .map(|pair| pair.0),
            Some(stamp("2026-03-27 23:30:00"))
        );
        for kind in ["week", "days", "", "second"] {
            assert_eq!(
                malta.calculate_interval("2026-03-28", kind, 1),
                None,
                "{kind} is v1's ValueError"
            );
        }
    }

    #[test]
    fn locale_line_is_v1s_sentence() {
        // v1 `PromptService.locale_line()`, at probe 2's instant.
        assert_eq!(
            malta().locale_line_at(fixed()),
            "User is currently in Sliema, Malta. The timezone is CET. They prefer en-GB and use the currency EUR. Use this information to better tailor your response."
        );
        let no_place = Fixed {
            location_name: Some(String::new()),
            ..malta()
        };
        assert_eq!(
            no_place.locale_line_at(fixed()),
            "The timezone is CET. They prefer en-GB and use the currency EUR. Use this information to better tailor your response."
        );
        let no_currency = Fixed {
            currency: None,
            ..malta()
        };
        let line = no_currency.locale_line_at(fixed());
        assert!(line.contains("They prefer en-GB."));
        assert!(!line.contains("use the currency"));
    }

    #[test]
    fn interval_units_are_v1s_three() {
        assert_eq!(Interval::parse("day"), Some(Interval::Day));
        assert_eq!(Interval::parse("hour"), Some(Interval::Hour));
        assert_eq!(Interval::parse("minute"), Some(Interval::Minute));
        assert_eq!(Interval::parse("week"), None);
        // `Span` has no `PartialEq`, so the units are compared field by field:
        // v1's `timedelta(days=1)` is 24 hours of absolute time, no day unit.
        let day = Interval::Day.span(1).expect("a day");
        assert_eq!(
            (day.get_days(), day.get_hours(), day.get_minutes()),
            (0, 24, 0)
        );
    }
}
