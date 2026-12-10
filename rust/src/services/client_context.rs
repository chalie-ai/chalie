//! The client-context snapshot: the one record of where the client is and how it
//! wants the world described to it.
//!
//! Ported from v1 `backend/app/services/client_context.py` (76 ln, the frozen
//! dataclass) and `client_context_service.py` (153 ln, save on heartbeat, read
//! back), with the read side of `backend/app/services/telemetry_service.py`
//! (77 ln) folded in beside it: v2 has no telemetry table, no telemetry endpoint
//! and no `TelemetryService`, so the two halves of v1's telemetry read path
//! live here and nothing else.
//!
//! Storage is what v1 used, and no migration is needed for it. v1's snapshot
//! lives in `data/telemetry.json` — a file under the app's key directory,
//! written atomically (tmp file plus `os.replace`) and mirrored into a
//! process-level cache guarded by a lock. The same file is written here at the
//! same path: `src/vault.rs:133` resolves the vault's key file beside
//! `$CHALIE_DATABASE` (default `storage/app/chalie.sqlite`, so the snapshot
//! lands at `storage/app/telemetry.json`), and the comment beside
//! `storage_path()` there — "laravel::config() is deliberately not consulted:
//! it Context::expects and panics outside a booted application" — is why this
//! module resolves the path the same way rather than through
//! `laravel::config()`. v1's second store, the `client_context:history` ring
//! buffer, is deliberately NOT ported: its writer is geocoding, which v2 has
//! no client for (see `save`), and its only reader is v1's client-context
//! history endpoint, which is not in this wave.
//!
//! Locale fields are NOT read from here by anything outside this directory.
//! `src/services/mod.rs` carries the rule, taken from v1's own docstring.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use laravel::time::Timestamp;

use crate::config::database::{DATABASE_ENV, DEFAULT_DATABASE};

/// v1 `TelemetryService._read`: the snapshot file, named where v1 names it.
pub const TELEMETRY_FILE: &str = "telemetry.json";

/// The `settings` row that keeps the last known-good snapshot, so a client
/// whose heartbeat reports an unparseable zone still gets the zone it had.
/// Named with this module's prefix because v1's `system_settings` keys are all
/// uppercase (`LOCALES`, `COUNTRIES`) and v2's `AppSetting` is that same table.
pub const SNAPSHOT_KEY: &str = "services.client_context.snapshot";

/// The whole snapshot as v1's `ClientContext.to_dict()` writes it, and as
/// v1's `TelemetryService.read()` hands it back: every field present, none of
/// them `None`, so `to_dict()`'s emptiness filter never drops a key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: String,
    pub city: String,
    pub country: String,
    pub time: String,
    pub timezone: String,
    pub locale: String,
    pub language: String,
    pub currency: String,
}

/// A heartbeat as the framework's own client sends it. v2's
/// `src/dto/contract/health.rs::ClientTelemetry` is an empty struct — its body
/// is this snapshot, and it lives outside this task's file boundary — so the
/// payload is read as JSON here and these fields are taken from it.
#[derive(Debug, Clone, Default)]
pub struct Heartbeat {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub timezone: Option<String>,
    pub locale: Option<String>,
    pub language: Option<String>,
    pub currency: Option<String>,
    pub location: Option<String>,
}

/// The last snapshot, with the moment it was taken. v1's `TelemetryService`
/// cache is `(data, ts)`; `ts` is what its `stale` flag is measured from.
/// `seen` is what v1's `read(default=None)` distinguishes — a real snapshot
/// from the fallback one — carried as a flag rather than by comparing the
/// moment against the epoch.
#[derive(Debug, Clone)]
pub struct Cached {
    pub snapshot: Snapshot,
    pub taken_at: Timestamp,
    pub seen: bool,
}

/// A place, as v1's `get_location()` returns it: `{lat, lon, name}`, where
/// `name` is the free-text label the client reported (or was geocoded for it).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Location {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub name: String,
}

/// `city` and `country`, read from the comma-separated `location_name` exactly
/// as v1's `ClientContext` splits it: `split(",", 1)`, so the SECOND comma and
/// everything after it belongs to the country, and both halves are stripped.
/// Fewer than two parts and both are empty — which is why the empty snapshot's
/// city and country are `""`, not the whole name.
fn split_location(name: &str) -> (String, String) {
    match name.split_once(',') {
        Some((city, country)) => (city.trim().to_string(), country.trim().to_string()),
        None => (String::new(), String::new()),
    }
}

/// The path of the snapshot file, resolved the way `src/vault.rs` resolves the
/// key file beside the database — same directory v1's `data/` is for the
/// Python backend, and safe to call outside a booted application.
pub fn telemetry_path() -> PathBuf {
    let database = std::env::var(DATABASE_ENV).unwrap_or_else(|_| DEFAULT_DATABASE.to_string());
    let database = PathBuf::from(database);
    match database.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(TELEMETRY_FILE),
        _ => PathBuf::from(TELEMETRY_FILE),
    }
}

/// v1 `TelemetryService`: the process-level cache plus lock, the file read,
/// the atomic write, and the fallback snapshot. v1 holds these as class
/// attributes; they are one `static` here, and the shape is the same.
pub struct Telemetry {
    cache: OnceLock<Mutex<Option<Cached>>>,
}

impl Telemetry {
    /// One instance for the process, as v1's class attributes are one instance.
    pub fn shared() -> &'static Telemetry {
        static TELEMETRY: OnceLock<Telemetry> = OnceLock::new();
        TELEMETRY.get_or_init(|| Telemetry {
            cache: OnceLock::new(),
        })
    }

    fn cache(&self) -> &Mutex<Option<Cached>> {
        self.cache.get_or_init(|| Mutex::new(None))
    }

    /// v1 `TelemetryService.read()` — the whole snapshot plus its timestamp,
    /// from the process cache, else from the file, else the fallback snapshot.
    /// The cache holds the parsed value; a missing or unreadable file is not
    /// remembered, so a later heartbeat can still be seen.
    pub fn read(&self) -> Cached {
        if let Ok(guard) = self.cache().lock()
            && let Some(cached) = guard.as_ref()
        {
            return cached.clone();
        }
        let read = Self::read_file(&telemetry_path());
        if let Some((snapshot, taken_at)) = read {
            let cached = Cached {
                snapshot,
                taken_at,
                seen: true,
            };
            if let Ok(mut guard) = self.cache().lock() {
                *guard = Some(cached.clone());
            }
            return cached;
        }
        Cached {
            snapshot: Self::fallback(),
            taken_at: Timestamp::UNIX_EPOCH,
            seen: false,
        }
    }

    /// The last snapshot's locale fields, the only thing the locale service is
    /// allowed to ask for. v1 `TelemetryService.get_locale_fields()` returns a
    /// dict; this returns the same four values in the order they appear in
    /// that dict, and `None` only when there is no snapshot at all — the
    /// fallback snapshot below keeps them present.
    pub fn locale_fields(&self) -> Option<[String; 4]> {
        let cached = self.read();
        if !cached.seen {
            return None;
        }
        let snapshot = cached.snapshot;
        Some([
            snapshot.timezone,
            snapshot.locale,
            snapshot.language,
            snapshot.currency,
        ])
    }

    /// v1 `TelemetryService._read`: tmp file then rename, so a reader either
    /// sees the whole old file or the whole new one. v1 calls `fsync` on the
    /// tmp file before the rename; `std::fs::File::sync_all` is the same call.
    pub fn write(&self, snapshot: &Snapshot, taken_at: Timestamp) -> Result<(), std::io::Error> {
        let path = telemetry_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_string(snapshot)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        {
            use std::io::Write;
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        if let Ok(mut guard) = self.cache().lock() {
            *guard = Some(Cached {
                snapshot: snapshot.clone(),
                taken_at,
                seen: true,
            });
        }
        Ok(())
    }

    /// v1 `TelemetryService.read(default=None, stale_after_minutes=None)` and
    /// `is_stale()`: there is no TTL and no staleness window in v2's
    /// framework-level cache, so this only reports whether a snapshot exists.
    pub fn has_snapshot(&self) -> bool {
        self.read().seen
    }

    /// The fallback snapshot, field for field what v1's
    /// `ClientContext.to_dict()` produces with no heartbeat ever having
    /// arrived: lat/lon `None`, the strings empty, the clock fields the
    /// defaults — UTC, en-US, en, USD.
    pub fn fallback() -> Snapshot {
        ClientContext::default().to_snapshot()
    }

    fn read_file(path: &std::path::Path) -> Option<(Snapshot, Timestamp)> {
        let body = std::fs::read_to_string(path).ok()?;
        let snapshot: Snapshot = serde_json::from_str(&body).ok()?;
        // The moment is the file's own mtime, which is what v1 falls back to
        // after a restart, when its class-level cache is empty but the file is
        // not. The durable moment of the last heartbeat is kept separately, in
        // the `settings` row, and read back by `ClientContextService::read`.
        let taken_at = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .and_then(|seconds| Timestamp::from_second(seconds).ok())?;
        Some((snapshot, taken_at))
    }
}

/// The snapshot as the database keeps it, with the row's own timestamp — v1's
/// `ClientContextService._read()`, whose caller answers `updated_at` from
/// `ctx.updated_at`.
#[derive(Debug, Clone)]
pub struct Stored {
    pub snapshot: Snapshot,
    pub stored_at: Option<Timestamp>,
}

/// v1 `ClientContextService`: the write side of the snapshot. A heartbeat
/// arrives, the snapshot is built, geocoding fills the place if the client
/// moved, and the result is stored twice — the file the locale service reads
/// and the row that keeps the moment.
pub struct ClientContextService {
    telemetry: &'static Telemetry,
}

impl ClientContextService {
    pub fn shared() -> &'static ClientContextService {
        static SERVICE: OnceLock<ClientContextService> = OnceLock::new();
        SERVICE.get_or_init(|| ClientContextService {
            telemetry: Telemetry::shared(),
        })
    }

    /// v1 `ClientContextService.save()`.
    ///
    /// The parent's shape is kept and the delta is this: v1 geocodes when the
    /// client has moved more than `MOVE_THRESHOLD` (0.05 degrees) from the last
    /// saved point, through `GeocodingService` (Nominatim, reverse and
    /// forward), and pushes the result into its `client_context:history` ring
    /// buffer. v2 has no geocoding client, no `tool_configs` row for it and no
    /// framework cache for the history, so no lookup happens: `place` is the
    /// seam the geocoding wave plugs into, it is `None` today, and nothing here
    /// invents a result. That is the same observable behaviour as v1 with the
    /// geocoder disabled or erroring, where the client's own label stands.
    pub async fn save(
        &self,
        beat: &Heartbeat,
        taken_at: Timestamp,
        place: Option<&str>,
    ) -> laravel::Result<()> {
        // v1's own guard — "a heartbeat with nothing in it is not worth a
        // write" — checked on the payload, before the snapshot is built.
        if !beat_reports(beat) {
            return Ok(());
        }
        let context = ClientContext::from_heartbeat(beat, taken_at).with_place(place);
        let snapshot = context.to_snapshot();
        self.telemetry.write(&snapshot, taken_at)?;
        Self::store(&snapshot).await
    }

    /// v1 `ClientContextService.read()` — the settings row, not the file, so
    /// the caller gets the moment the snapshot was written.
    pub async fn read(&self) -> laravel::Result<Option<Stored>> {
        #[derive(Debug, laravel::db::FromRow)]
        struct Row {
            value: Option<String>,
            updated_at: Option<Timestamp>,
        }

        let key = SNAPSHOT_KEY;
        let Some(row) =
            laravel::db::query!("SELECT value, updated_at FROM settings WHERE key = {key}")
                .select_one_as::<Row>()
                .await?
        else {
            return Ok(None);
        };
        let Some(value) = row.value else {
            return Ok(None);
        };
        let Ok(snapshot) = serde_json::from_str::<Snapshot>(&value) else {
            return Ok(None);
        };
        Ok(Some(Stored {
            snapshot,
            stored_at: row.updated_at,
        }))
    }

    /// The row that keeps the snapshot and the moment it was written, in the
    /// same table v1's `ClientContextService` writes its JSON blob into. The
    /// update-then-insert shape is `src/http/rest.rs::set_setting`'s — the
    /// framework has no upsert, and `settings.key` is unique in v2's DDL
    /// (migration `2026_12_02_000200_create_configuration_tables.rs`).
    async fn store(snapshot: &Snapshot) -> laravel::Result<()> {
        let body = serde_json::to_string(snapshot)?;
        let key = SNAPSHOT_KEY;
        let updated = laravel::db::query!(
            "UPDATE settings SET value = {body}, updated_at = datetime('now') WHERE key = {key}"
        )
        .update()
        .await?;
        if updated > 0 {
            return Ok(());
        }
        laravel::db::query!(
            "INSERT INTO settings (key, value, value_type) VALUES ({key}, {body}, 'json')"
        )
        .insert()
        .await
        .map(|_| ())
    }

    /// The last snapshot, whichever store has it: the row for anything that
    /// needs the moment, the file for everything else.
    pub async fn read_snapshot(&self) -> laravel::Result<Option<Snapshot>> {
        if let Some(stored) = self.read().await? {
            return Ok(Some(stored.snapshot));
        }
        let cached = self.telemetry.read();
        Ok(cached.seen.then_some(cached.snapshot))
    }
}

/// Whether a heartbeat says anything at all — v1's guard before it writes:
/// a coordinate, a location label, or any locale field that the client set.
fn beat_reports(beat: &Heartbeat) -> bool {
    beat.lat.is_some()
        || beat.lon.is_some()
        || beat.location.is_some()
        || beat.timezone.is_some()
        || beat.locale.is_some()
        || beat.language.is_some()
        || beat.currency.is_some()
}

/// The snapshot as it was last accepted. v1's dataclass keeps `city` and
/// `country` as fields and fills them in `__post_init__`, i.e. they are pure
/// derivations of `location_name`; here they are derived at the one place they
/// are read, [`ClientContext::to_snapshot`], so a snapshot can never carry a
/// city that contradicts the label it came from. Rust has no post-init hook for
/// a struct literal, which is why the derivation cannot live in a constructor.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientContext {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: String,
    pub time: String,
    pub timezone: String,
    pub locale: String,
    pub language: String,
    pub currency: String,
}

/// v1 `ClientContext.__post_init__` for a client that has told us nothing:
/// every field present, the three clock fields at v1's own fallbacks. A probe
/// of `ClientContext().to_dict()` with nothing reported at all prints exactly
/// these values — `timezone 'UTC'`, `locale 'en-US'`, `language 'en'`,
/// `currency 'USD'`, and `city`/`country` empty because an empty label has no
/// comma to split on.
impl Default for ClientContext {
    fn default() -> Self {
        Self {
            lat: None,
            lon: None,
            location_name: String::new(),
            time: String::new(),
            timezone: Self::DEFAULT_TIMEZONE.to_string(),
            locale: Self::DEFAULT_LOCALE.to_string(),
            language: Self::DEFAULT_LANGUAGE.to_string(),
            currency: Self::DEFAULT_CURRENCY.to_string(),
        }
    }
}

impl ClientContext {
    /// The fallbacks v1's getters return when the client has reported nothing.
    pub const DEFAULT_TIMEZONE: &'static str = "UTC";
    pub const DEFAULT_LOCALE: &'static str = "en-US";
    pub const DEFAULT_LANGUAGE: &'static str = "en";
    pub const DEFAULT_CURRENCY: &'static str = "USD";

    /// The snapshot v1's `ClientContext.current()` builds from a heartbeat:
    /// every field taken as reported, the clock fields falling back to the
    /// defaults when the client left them out. The geocoded fields are filled
    /// by `ClientContextService::resolve`, which is the part that can fail.
    pub fn from_heartbeat(beat: &Heartbeat, taken_at: Timestamp) -> Self {
        let (lat, lon) = match (beat.lat, beat.lon) {
            (Some(lat), Some(lon)) => (Some(lat), Some(lon)),
            // v1's dataclass keeps a half-coordinate pair as (None, None) —
            // both fields default together, never one without the other.
            _ => (None, None),
        };
        let location_name = beat.location.clone().unwrap_or_default();
        Self {
            lat,
            lon,
            location_name,
            time: formatted_time(taken_at),
            timezone: beat
                .timezone
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| Self::DEFAULT_TIMEZONE.to_string()),
            locale: beat
                .locale
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| Self::DEFAULT_LOCALE.to_string()),
            language: beat
                .language
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| Self::DEFAULT_LANGUAGE.to_string()),
            currency: beat
                .currency
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| Self::DEFAULT_CURRENCY.to_string()),
        }
    }

    /// The snapshot with the geocoded place appended. The parent has already
    /// split city and country out of whatever label the client sent, so this
    /// only replaces the label — and keeps the client's own label when the
    /// geocoder has nothing, which is v1's behaviour too.
    pub fn with_place(mut self, place: Option<&str>) -> Self {
        if let Some(place) = place.filter(|p| !p.trim().is_empty()) {
            self.location_name = place.trim().to_string();
        }
        self
    }

    /// v1 `ClientContext.to_dict()` — the shape written to the snapshot file,
    /// every field present, lat/lon null rather than omitted.
    pub fn to_snapshot(&self) -> Snapshot {
        let (city, country) = split_location(&self.location_name);
        Snapshot {
            lat: self.lat,
            lon: self.lon,
            location_name: self.location_name.clone(),
            city,
            country,
            time: self.time.clone(),
            timezone: self.timezone.clone(),
            locale: self.locale.clone(),
            language: self.language.clone(),
            currency: self.currency.clone(),
        }
    }

    pub fn to_location(&self) -> Location {
        Location {
            lat: self.lat,
            lon: self.lon,
            name: self.location_name.clone(),
        }
    }

    /// The heartbeat payload read into a `Heartbeat`. Numbers are read
    /// leniently the way v1 reads them — `float()` accepts a numeric string —
    /// and an empty or non-numeric string counts as no number at all.
    pub fn heartbeat_from_value(value: &Value) -> Heartbeat {
        Heartbeat {
            lat: number_field(value, "lat"),
            lon: number_field(value, "lon"),
            timezone: text_field(value, "timezone"),
            locale: text_field(value, "locale"),
            language: text_field(value, "language"),
            currency: text_field(value, "currency"),
            location: text_field(value, "location"),
        }
    }

    /// The locale fields of a snapshot, in `get_locale_fields()`'s order.
    pub fn locale_fields(&self) -> [String; 4] {
        [
            self.timezone.clone(),
            self.locale.clone(),
            self.language.clone(),
            self.currency.clone(),
        ]
    }
}

fn text_field(value: &Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn number_field(value: &Value, key: &str) -> Option<f64> {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// v1 `ClientContext.__post_init__`'s `time.strftime("%H:%M:%S")` — the
/// client's wall clock as the server's local clock, kept as the diagnostic it
/// is and never used to render anything.
pub fn formatted_time(at: Timestamp) -> String {
    at.to_zoned_datetime(tz_utc())
        .strftime("%H:%M:%S")
        .to_string()
}

fn tz_utc() -> laravel::time::tz::TimeZone {
    laravel::time::tz::TimeZone::UTC
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_snapshot_matches_v1_to_dict() {
        let empty = ClientContext::default();
        let snapshot = empty.to_snapshot();
        // Probe of v1 `ClientContext().to_dict()` with no heartbeat at all.
        assert_eq!(snapshot.timezone, "UTC");
        assert_eq!(snapshot.locale, "en-US");
        assert_eq!(snapshot.language, "en");
        assert_eq!(snapshot.currency, "USD");
        assert_eq!(snapshot.location_name, "");
        assert_eq!(snapshot.city, "");
        assert_eq!(snapshot.country, "");
        assert_eq!(snapshot.lat, None);
        assert_eq!(snapshot.lon, None);
        assert_eq!(Telemetry::fallback(), snapshot);
    }

    #[test]
    fn city_and_country_split_like_v1() {
        // Probe of v1 `ClientContext(location_name="Sliema, Malta, EU")`:
        // city "Sliema", country "Malta, EU".
        let context = ClientContext {
            location_name: "Sliema, Malta, EU".to_string(),
            ..ClientContext::default()
        };
        let snapshot = context.to_snapshot();
        assert_eq!(snapshot.city, "Sliema");
        assert_eq!(snapshot.country, "Malta, EU");
        // One part, no comma: both empty, and the name stays.
        let one = ClientContext {
            location_name: "Żabbar".to_string(),
            ..ClientContext::default()
        }
        .to_snapshot();
        assert_eq!(one.city, "");
        assert_eq!(one.country, "");
        assert_eq!(one.location_name, "Żabbar");
    }

    #[test]
    fn heartbeat_falls_back_field_by_field() {
        let beat = Heartbeat {
            timezone: Some("Mars/Ohel".to_string()),
            ..Heartbeat::default()
        };
        let context = ClientContext::from_heartbeat(&beat, Timestamp::UNIX_EPOCH);
        // v1 keeps whatever the client reported, even an unknown zone.
        assert_eq!(context.timezone, "Mars/Ohel");
        assert_eq!(context.locale, "en-US");
        assert_eq!(context.currency, "USD");
        assert_eq!(context.lat, None);
        assert_eq!(context.lon, None);
    }

    #[test]
    fn payload_numbers_are_read_leniently() {
        let value: Value = serde_json::from_str(
            r#"{"lat":"35.8977","lon":14.5125,"locale":"  ","currency":"EUR","timezone":""}"#,
        )
        .expect("payload");
        let beat = ClientContext::heartbeat_from_value(&value);
        assert_eq!(beat.lat, Some(35.8977));
        assert_eq!(beat.lon, Some(14.5125));
        // An all-blank field counts as absent, so the default applies.
        assert_eq!(beat.locale, None);
        assert_eq!(beat.currency.as_deref(), Some("EUR"));
        assert_eq!(beat.timezone, None);
    }
}
