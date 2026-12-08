use crate::dto::response::provider::Provider;
use laravel::db::{self, FromRow};
use laravel::time::Timestamp;
use std::collections::HashMap;

pub const NEW: &str = "-1";

pub async fn settings(keys: &[&str]) -> laravel::Result<HashMap<String, String>> {
    let mut rows = HashMap::new();

    for key in keys {
        if let Some(value) = setting_get(key).await? {
            rows.insert((*key).to_string(), value);
        }
    }

    Ok(rows)
}

/// One `settings` row in the shape v1's model reads before it decides which half
/// holds the answer (`backend/models/setting.py:92-96`).
#[derive(Debug, Clone, FromRow)]
pub struct SettingRow {
    pub value: Option<String>,
    pub is_sensitive: i64,
    pub encrypted_value: Option<String>,
}

/// v1 `Setting.get_value` (`backend/models/setting.py:82-96`): a non-sensitive row
/// is its plain `value`; a sensitive row is `base64 → vault.decrypt_str` of
/// `encrypted_value`.
///
/// The vault failure is deliberately NOT swallowed here, and that is per-surface in
/// v1, not a style choice: settings and tool-config reads re-raise
/// `VaultLockedError` (`models/setting.py:94-95`, `models/tool_config.py:109-110`)
/// so the caller answers 5xx, while only the provider credential read turns it into
/// a null (`provider_db_service.py:63-65` — see `SecretRow::unsealed`). Do not
/// launder this into `.ok()`.
pub async fn setting_get(key: &str) -> laravel::Result<Option<String>> {
    let row =
        db::query!("SELECT value, is_sensitive, encrypted_value FROM settings WHERE key = {key}")
            .select_one_as::<SettingRow>()
            .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    // v1 `:93`: the sealed half only answers when the row is marked sensitive AND
    // actually holds a blob; otherwise the plain `value` is the answer — which is
    // null for a sensitive row that has never been written (the seeder seeds
    // `api_key` exactly that way, `database/seeders/settings.rs:24-30`).
    if row.is_sensitive == 0 {
        return Ok(row.value);
    }

    let Some(sealed) = row.encrypted_value.filter(|text| !text.is_empty()) else {
        return Ok(row.value);
    };

    let blob = match b64_decode(&sealed) {
        Some(blob) => blob,
        // v1: `base64.b64decode` raises, the resource's `except Exception` catches it
        // and the caller names the surface (`api/system.py:489-491`).
        None => return Err(laravel::Error::msg("stored setting is not base64")),
    };

    crate::vault::decrypt_str(&blob)
        .map(Some)
        .map_err(|error| laravel::Error::msg(format!("setting could not be unsealed: {error}")))
}

pub async fn setting_put(key: &str, value: &str) -> laravel::Result<()> {
    set_setting(key, value, "string", None).await
}

/// v1 `Setting.set(key, str(days), "int")` — the value_type is stored as `int`,
/// not `string`, so a later typed read coerces the same way Python does.
pub async fn setting_put_int(key: &str, value: i64) -> laravel::Result<()> {
    set_setting(key, &value.to_string(), "int", None).await
}

pub fn iso(value: Timestamp) -> String {
    value.strftime("%Y-%m-%dT%H:%M:%S%.f%:z").to_string()
}

pub fn utc_now() -> String {
    iso(laravel::now().timestamp())
}

/// The three wire types a threads route accepts, with the transcript channel
/// each resolves to — v1 `configs/channels.config_for` + `ThreadScope.DEFAULT`.
const TYPES: [(&str, &str); 3] = [
    ("user", "user"),
    ("scheduled", "schedule"),
    ("discovery", "discovery"),
];

/// v1 `ThreadScope.from_query` / `from_form`: a `type` names the channel its
/// config reads and writes. Naming none is the human chat surface, not an
/// error; naming one that does not exist is a 400, never a silent fallback.
pub fn channel(config_type: Option<&str>) -> laravel::Result<&'static str> {
    let name = match config_type.filter(|value| !value.is_empty()) {
        Some(value) => value,
        None => return Ok("user"),
    };

    for (type_, target) in TYPES {
        if type_ == name {
            return Ok(target);
        }
    }

    laravel::abort!(400, "Invalid type")
}

/// v1 `ThreadScope.from_query` / `from_form`: only the single-turn read and the
/// stop are ever addressed by `channel`, so a `channel` query param on any
/// other threads route is a 400 rather than a silent landing on the type's.
pub fn addressed_by_type(present: Option<&str>) -> laravel::Result<()> {
    if present.is_some() {
        laravel::abort!(
            400,
            "Only a single-turn read or stop is addressed by channel"
        );
    }

    Ok(())
}

/// v1 `ThreadScope.turn_target`: the channel of a block addressed either by
/// `type`, like every other route, or by the `channel` of a watchable delegate
/// turn, which has no ConfigType of its own. Both at once is ambiguous.
pub fn target(config_type: Option<&str>, by_channel: Option<&str>) -> laravel::Result<String> {
    let named = by_channel.filter(|value| !value.is_empty());

    if named.is_none() {
        return Ok(self::channel(config_type)?.to_owned());
    }

    if config_type.filter(|value| !value.is_empty()).is_some() {
        laravel::abort!(400, "Pass type or channel, not both");
    }

    let named = named.unwrap_or_default();

    if delegate_type(named).is_none() {
        laravel::abort!(400, "Invalid channel");
    }

    Ok(named.to_owned())
}

/// The `{id}` of a threads action. An id is the turn it acts on; the `-1`
/// upsert sentinel, `0` and an omitted id all mean "the channel's current
/// thread", which v1 answers as no thread at all until a message makes one.
pub fn turn(raw: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    match raw.parse::<i64>() {
        Ok(number) if number > 0 => Ok(Some(number)),
        Ok(_) => Ok(None),
        Err(_) => laravel::abort!(404, "Not found"),
    }
}

/// The `type` a resolved `channel` came back with, for a block the client
/// addresses by channel alone (`turn_target`) — a watchable delegate turn has
/// no ConfigType, so its block carries `type` null.
pub fn type_of(channel: &str) -> Option<&'static str> {
    TYPES
        .iter()
        .find(|(_, name)| *name == channel)
        .map(|(type_, _)| *type_)
}

/// v1 `configs.enums.channels.WATCHABLE_DELEGATE_CHANNELS` — the delegate kinds
/// whose own turns a side panel reads.
const DELEGATES: [&str; 5] = [
    "delegate:pim",
    "delegate:web_browse",
    "delegate:web_search",
    "delegate:code_agent",
    "delegate:subtask",
];

/// v1 `configs.enums.channels.delegate_type`: the delegate tool a watchable
/// delegate channel belongs to — a subagent's own `delegate:{type}:{agent_id}`,
/// or the bare `delegate:{type}` older turns ran on. `None` for anything else.
pub fn delegate_type(channel: &str) -> Option<&'static str> {
    let bare = match channel.rsplit_once(':') {
        Some((base, tail)) if is_agent_id(base, tail) => base,
        _ => channel,
    };

    DELEGATES
        .iter()
        .find(|name| **name == bare)
        .and_then(|name| name.strip_prefix("delegate:"))
}

/// v1 `configs.enums.channels.delegate_agent_id`: `channel` is a subagent's own
/// channel when its tail is a canonical number on a watchable delegate base.
fn is_agent_id(base: &str, tail: &str) -> bool {
    DELEGATES.contains(&base)
        && !tail.is_empty()
        && tail.bytes().all(|byte| byte.is_ascii_digit())
        && tail
            .parse::<i64>()
            .is_ok_and(|number| number.to_string() == tail)
}

/// v1 `ProviderCacheService.chat_provider`: the provider a thread's next message
/// runs on — its own while that row is still configured, else the selected one
/// (`selected_provider_id`), else the first configured one by name, and `None`
/// only when no provider row exists at all.
pub async fn chat_provider(wanted: Option<i64>) -> laravel::Result<Option<i64>> {
    if let Some(number) = wanted
        && configured(number).await?
    {
        return Ok(wanted);
    }

    let pinned = setting_get("selected_provider_id")
        .await?
        .and_then(|value| value.trim().parse::<i64>().ok());

    if let Some(number) = pinned
        && configured(number).await?
    {
        return Ok(pinned);
    }

    Ok(
        db::query!("SELECT id FROM providers ORDER BY name ASC LIMIT 1")
            .select_one()
            .await?
            .and_then(|row| row.try_get::<i64>("id").ok()),
    )
}

async fn configured(number: i64) -> laravel::Result<bool> {
    Ok(db::query!("SELECT id FROM providers WHERE id = {number}")
        .select_one()
        .await?
        .is_some())
}

const MINOR: [&str; 15] = [
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "of", "on", "or", "the", "to", "with",
];

// Pagination lives with the query DTOs — `crate::dto::query::window` is the one
// clamp, and the `Listing`/`ThreadListQuery`/`BlockedQuery` accessors call it.
// Handlers that need the raw triple call it directly.

/// v1 `Endpoint::require_create_sentinel` (`backend/api/endpoint.py:140-146`):
/// an id-less or `-1` call is the sentinel form — an action addressed to one
/// resource has no per-id lookup to miss, so any real id is a 404.
pub fn sentinel(raw: Option<&str>) -> laravel::Result<()> {
    if !matches!(raw, None | Some(NEW)) {
        laravel::abort!(404, "Not found");
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Settings — v1 `Setting` (backend/models/setting.py:81-148).
// ---------------------------------------------------------------------------

/// v1 `Setting.set` plain branch (`backend/models/setting.py:98-141`): update the
/// `value` and clear any `encrypted_value` when the row exists, otherwise insert
/// it with its `value_type` and `description`. Not for sensitive rows — v1 seeds
/// those by migration and seals them through the vault.
pub async fn setting_set(
    key: &str,
    value: &str,
    value_type: &str,
    description: &str,
) -> laravel::Result<()> {
    set_setting(key, value, value_type, Some(description)).await
}

#[derive(Debug, Clone, FromRow)]
struct Sensitivity {
    is_sensitive: i64,
}

/// The one implementation of v1 `Setting.set` (`backend/models/setting.py:98-141`)
/// that both arities call: `setting_put` is the `'string', None` default call the
/// settings API makes, `setting_set` supplies the `value_type`/`description` the
/// insert branch needs.
///
/// The row's own `is_sensitive` flag decides where the value goes — a sensitive row
/// stores `base64(vault.encrypt_str(value))` in `encrypted_value` and clears the
/// plain column (`:114-124`), a non-sensitive row does the reverse (`:126-133`). The
/// vault error propagates: v1 re-raises and `api/system.py:509-511` answers
/// 500 "Failed to save setting". An absent row is inserted non-sensitive, per v1's
/// own comment at `:136` — "sensitive rows must be seeded by migration".
async fn set_setting(
    key: &str,
    value: &str,
    value_type: &str,
    description: Option<&str>,
) -> laravel::Result<()> {
    let existing = db::query!("SELECT is_sensitive FROM settings WHERE key = {key}")
        .select_one_as::<Sensitivity>()
        .await?;

    let Some(existing) = existing else {
        let description = description.map(str::to_owned);

        return db::query!(
            "INSERT INTO settings (key, value, value_type, description)
             VALUES ({key}, {value}, {value_type}, {description})"
        )
        .insert()
        .await
        .map(|_| ());
    };

    if existing.is_sensitive == 0 {
        return db::query!(
            "UPDATE settings SET value = {value}, encrypted_value = NULL,
                updated_at = datetime('now') WHERE key = {key}"
        )
        .update()
        .await
        .map(|_| ());
    }

    let sealed = seal(value)
        .map_err(|error| laravel::Error::msg(format!("setting could not be sealed: {error}")))?;

    db::query!(
        "UPDATE settings SET encrypted_value = {sealed}, value = NULL,
            updated_at = datetime('now') WHERE key = {key}"
    )
    .update()
    .await
    .map(|_| ())
}

/// v1 `Setting.delete_key` (`backend/models/setting.py:144-148`) — clearing a pin
/// removes the row rather than blanking it.
pub async fn setting_delete(key: &str) -> laravel::Result<()> {
    db::query!("DELETE FROM settings WHERE key = {key}")
        .delete()
        .await?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Providers — v1 `ProviderDbService` (backend/services/provider_db_service.py).
// ---------------------------------------------------------------------------

/// The settings key pinning each provider role — v1 `_provider_roles`'
/// `role_by_key` (`provider_db_service.py:426-430`).
pub const SELECTED: &str = "selected_provider_id";
pub const VISION: &str = "vision_provider_id";
pub const DELEGATE: &str = "delegate_provider_id";

/// The 409 a delete answers when the provider still holds a role —
/// `PROVIDER_IN_USE_MSG` (`provider_db_service.py:21-24`), which
/// `provider_probe.SAFE_VALIDATION_MESSAGES` allowlists verbatim, so the
/// constant is the whole user-facing message.
pub const PROVIDER_IN_USE: &str = "This provider is in use as the main, vision, or delegate provider and cannot be deleted. Clear or reassign that role first.";

/// One `providers` row as every provider read path hands it back: v1
/// `_provider_to_dict` (`provider_db_service.py:70-91`) with the credential
/// dropped, which is exactly `api/response/provider.py:Provider.from_row`.
#[derive(Debug, Clone, FromRow)]
pub struct ProviderRow {
    pub id: i64,
    pub name: String,
    pub platform: String,
    pub model: String,
    pub host: Option<String>,
    pub dimensions: Option<i64>,
    pub timeout: Option<i64>,
    pub supports_vision: bool,
    pub context_window: Option<i64>,
}

impl ProviderRow {
    pub fn dto(&self) -> Provider {
        Provider {
            id: self.id,
            name: self.name.clone(),
            platform: self.platform.clone(),
            model: self.model.clone(),
            host: self.host.clone(),
            dimensions: self.dimensions,
            timeout: self.timeout,
            supports_vision: self.supports_vision,
            context_window: self.context_window,
        }
    }
}

/// v1 `ProviderDbService.get_provider_by_id` (`provider_db_service.py:104-108`).
pub async fn provider_by_id(number: i64) -> laravel::Result<Option<ProviderRow>> {
    db::query!(
        "SELECT id, name, platform, model, host, dimensions, timeout, supports_vision, context_window
         FROM providers WHERE id = {number}"
    )
    .select_one_as::<ProviderRow>()
    .await
}

/// v1 `ProviderDbService._provider_roles` (`provider_db_service.py:417-455`): a
/// role is held when its stored value parses to this id. A non-numeric value is
/// a corrupted pin — v1 logs it and treats it as unassigned, never as a match.
pub async fn provider_in_use(number: i64) -> laravel::Result<bool> {
    let rows = db::query!(
        "SELECT value FROM settings
         WHERE key IN ('selected_provider_id', 'vision_provider_id', 'delegate_provider_id')"
    )
    .select()
    .await?;

    Ok(rows.iter().any(|row| {
        row.try_get::<Option<String>>("value")
            .ok()
            .flatten()
            .and_then(|value| value.trim().parse::<i64>().ok())
            == Some(number)
    }))
}

/// The provider id a pin setting names, or `None` when it is absent, blank or
/// not a number — v1 reads it with `int(value)` inside a `try` and falls through
/// on anything else (`provider_db_service.py:466-471`, `:496-505`).
async fn pin(key: &str) -> laravel::Result<Option<i64>> {
    Ok(setting_get(key)
        .await?
        .and_then(|value| value.trim().parse::<i64>().ok()))
}

/// v1 `ProviderDbService.get_selected_provider` (`provider_db_service.py:464-472`).
pub async fn selected_provider() -> laravel::Result<Option<ProviderRow>> {
    Ok(match pin(SELECTED).await? {
        Some(number) => provider_by_id(number).await?,
        None => None,
    })
}

/// v1 `_resolve_vision_provider` (`provider_db_service.py:494-510`): the explicit
/// pin while it names a vision-capable row, else the selected provider when that
/// one supports vision, else nothing.
pub async fn vision_provider() -> laravel::Result<(Option<ProviderRow>, &'static str)> {
    if let Some(number) = pin(VISION).await?
        && let Some(row) = provider_by_id(number).await?
        && row.supports_vision
    {
        return Ok((Some(row), "explicit"));
    }

    if let Some(row) = selected_provider().await?
        && row.supports_vision
    {
        return Ok((Some(row), "auto"));
    }

    Ok((None, "none"))
}

/// v1 `_resolve_delegate_provider` (`provider_db_service.py:543-557`): the
/// explicit pin while it names a row, else the selected provider — no vision
/// requirement, and clearing the pin always falls back rather than disabling.
pub async fn delegate_provider() -> laravel::Result<(Option<ProviderRow>, &'static str)> {
    if let Some(number) = pin(DELEGATE).await?
        && let Some(row) = provider_by_id(number).await?
    {
        return Ok((Some(row), "explicit"));
    }

    match selected_provider().await? {
        Some(row) => Ok((Some(row), "auto")),
        None => Ok((None, "none")),
    }
}

/// One provider row's sealed credential, as the `providers.api_key` column holds
/// it. The column is declared BLOB but v1 writes TEXT
/// (`base64.b64encode(...)`, `provider_db_service.py:54-57`), so it reads as text.
#[derive(Debug, Clone, FromRow)]
pub struct SecretRow {
    pub id: i64,
    pub api_key: Option<String>,
}

impl SecretRow {
    /// v1 `_unseal_api_key` + `_provider_to_dict` (`provider_db_service.py:59-91`):
    /// the column is base64 of the vault's `nonce || ciphertext || tag`. Provider
    /// reads are the ONE surface that swallows the vault — `:63-64` catches
    /// `VaultLockedError` and answers `None`, and `:82-88` catches anything else,
    /// logs it and sets `decrypt_failed: true` on the row dict. Both answer a null
    /// `api_key`, so the wire is the same; the distinction is kept here because it
    /// is not the same thing, and a rotated DEK must not be indistinguishable from a
    /// locked vault.
    #[must_use]
    pub fn unsealed(&self) -> Unsealed {
        let Some(sealed) = self.api_key.as_deref().filter(|value| !value.is_empty()) else {
            return Unsealed::default();
        };

        let blob = match b64_decode(sealed) {
            // v1's `base64.b64decode` raises, `_provider_to_dict`'s
            // `except Exception` catches it and marks the row.
            None => return Unsealed::failed(),
            Some(blob) => blob,
        };

        match crate::vault::decrypt_str(&blob) {
            Ok(value) => Unsealed {
                api_key: Some(value),
                decrypt_failed: false,
            },
            // `:63-64`: a sealed vault is a clean null, not a failure.
            Err(crate::vault::VaultError::Locked) => Unsealed::default(),
            Err(_) => Unsealed::failed(),
        }
    }
}

/// v1 `_seal_api_key` (`provider_db_service.py:54-57`) and `Setting.set`'s sensitive
/// branch (`models/setting.py:118-121`) — both write the identical at-rest form,
/// `base64(vault.encrypt_str(value))`, so it is one function here too. Used by the
/// sensitive-settings write; the provider create/update path still needs the probe.
///
/// # Errors
///
/// Propagates the vault error: v1 raises here and the caller answers 500.
pub fn seal(value: &str) -> crate::vault::Result<String> {
    Ok(b64_encode(&crate::vault::encrypt_str(value)?))
}

/// What unsealing one provider credential produced — v1's `api_key` plus the
/// `decrypt_failed` flag of `provider_db_service.py:87`. The flag is never on v1's
/// wire either: `api/response/provider.py:from_row` strips `api_key` and never
/// copies the flag, and `api/response/provider_credential.py` has no such field, so
/// callers put `api_key` on the wire and use the flag only for the log v1 emits.
#[derive(Debug, Clone, Default)]
pub struct Unsealed {
    pub api_key: Option<String>,
    pub decrypt_failed: bool,
}

impl Unsealed {
    fn failed() -> Self {
        Self {
            api_key: None,
            decrypt_failed: true,
        }
    }
}

/// The credential half of one `providers` row — the sealed `api_key` column on
/// its own, which is all v1's credential read path selects
/// (`provider_db_service.py:104-108` read through `_unseal_api_key`).
pub async fn provider_secret(number: i64) -> laravel::Result<Option<SecretRow>> {
    db::query!("SELECT id, api_key FROM providers WHERE id = {number}")
        .select_one_as::<SecretRow>()
        .await
}

// ---------------------------------------------------------------------------
// base64 — v1 uses `base64.b64encode` / `b64decode` on credential material.
// ---------------------------------------------------------------------------

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard-alphabet base64 with padding, byte-for-byte what Python's
/// `base64.b64encode` emits. Built here because the crate pulls in no base64
/// dependency and `laravel-rust` 0.2.0 exposes none — see the porting report.
pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        let bits = (u32::from(chunk[0]) << 16) | (u32::from(second) << 8) | u32::from(third);
        let mut group = [
            ALPHABET[((bits >> 18) & 63) as usize] as char,
            ALPHABET[((bits >> 12) & 63) as usize] as char,
            ALPHABET[((bits >> 6) & 63) as usize] as char,
            ALPHABET[(bits & 63) as usize] as char,
        ];

        if chunk.len() < 3 {
            group[3] = '=';
        }

        if chunk.len() < 2 {
            group[2] = '=';
        }

        out.extend(group);
    }

    out
}

/// `base64.b64decode` in strict form: a wrong length, a character outside the
/// alphabet, or padding anywhere but the tail is `None`, not a partial decode.
pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();

    if !text.len().is_multiple_of(4) {
        return None;
    }

    let mut out = Vec::with_capacity(text.len() / 4 * 3);

    for chunk in text.as_bytes().chunks(4) {
        let mut bits = 0_u32;
        let mut padded = 0_usize;

        for byte in chunk {
            let code = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => {
                    padded += 1;
                    0
                }
                _ => return None,
            };

            bits = (bits << 6) | u32::from(code);
        }

        if padded > 2 || chunk[..4 - padded].contains(&b'=') {
            return None;
        }

        out.push(((bits >> 16) & 255) as u8);

        if padded < 2 {
            out.push(((bits >> 8) & 255) as u8);
        }

        if padded < 1 {
            out.push((bits & 255) as u8);
        }
    }

    Some(out)
}

pub fn humanize(segment: &str) -> String {
    segment
        .split('_')
        .filter(|word| !word.is_empty())
        .enumerate()
        .map(|(index, word)| {
            if index > 0 && MINOR.contains(&word.to_lowercase().as_str()) {
                return word.to_string();
            }

            let mut letters = word.chars();
            let first = letters.next().unwrap_or_default();

            format!("{}{}", first.to_uppercase(), letters.as_str())
        })
        .collect::<Vec<String>>()
        .join(" ")
}
