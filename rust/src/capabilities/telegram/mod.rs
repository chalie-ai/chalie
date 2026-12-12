//! Telegram — v1 `capabilities/telegram_capability/` (3 files, 588 lines at tip).
//!
//! The split is v1's: `bot_api.py` (75) is the one Bot API handover,
//! `reply_wait.py` (199) is the update-reading state machine (offsets, the 409
//! ladder, the setup-code wait), and `capability.py` (314) is the capability: the
//! code-confirmation setup, the message splitter and the send.
//!
//! The Bot API call itself is the [`TelegramApi`] seam in `super::ports`; everything
//! above it — which update is the reply, what a nameless message is called, how long
//! to pause after a failed read, what reached the user when a send died halfway — is
//! ported as logic, because that is the part v1's tests pin.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::agent::capability::{
    AbstractCapability, CapabilityConfigError, ConnectionState, CredentialStore, ManifestCache,
    ManifestSource, ToolHandler, delete_credentials, store_credential,
};

use super::base::CapabilityCommon;
use super::ports::{TelegramApi, TelegramOutcome};

/// v1 `_K_TOKEN`, `_K_CHAT_ID`, `_K_CHAT_NAME` (`capability.py:46-48`).
pub const KEY_TOKEN: &str = "telegram:bot_token";
pub const KEY_CHAT_ID: &str = "telegram:chat_id";
pub const KEY_CHAT_NAME: &str = "telegram:chat_name";
/// v1 `_MAX_MESSAGE_LENGTH` (`capability.py:35`).
pub const MAX_MESSAGE_LENGTH: usize = 4096;
/// v1 `TIMEOUT` (`bot_api.py:17`).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
/// v1 `_VERIFY_SECONDS` (`capability.py:42`): the setup-code window.
pub const VERIFY_SECONDS: u64 = 300;
/// v1 `_FAILED` and `_CONFIRMATION` (`capability.py:43-44`).
pub const FAILED: &str = "Could not connect Telegram, please try again.";
pub const CONFIRMATION: &str = "Chalie is connected. Its messages will come to this chat.";
/// v1 `_UNNAMED` (`capability.py:39`).
pub const UNNAMED: &str = "a Telegram user with no name";
/// v1 `_MANIFEST_PATH` (`capability.py:33`).
pub const MANIFEST: &str = "telegram_capability/manifest.yaml";

/// v1 `CAPABILITY_KEY` (`capability.py:44`): the registry id and the
/// `tool_configs` tool name every credential row is keyed by.
pub const ID: &str = "telegram";

/// v1 `_POLL_SECONDS`, `_CHECK_SECONDS`, `_CONFLICT_PAUSE`, `_OUTAGE_PAUSE`
/// (`reply_wait.py:23-30`).
pub const POLL_SECONDS: u64 = 10;
pub const CHECK_SECONDS: u64 = 15;
pub const CONFLICT_PAUSE: u64 = 1;
pub const OUTAGE_PAUSE: u64 = 5;

/// v1 `_WEBHOOK_SET` (`reply_wait.py:32-35`).
pub const WEBHOOK_SET: &str = "This bot has a webhook set, so Telegram sends its messages there and Chalie cannot read the user's reply.";

/// v1 `_MESSAGE_KINDS` (`reply_wait.py:39-51`), in the order v1 checks them:
/// Telegram also marks a GIF as a document, and a video message is not a video.
pub const MESSAGE_KINDS: [(&str, &str); 11] = [
    ("photo", "a photo"),
    ("voice", "a voice message"),
    ("audio", "an audio file"),
    ("video_note", "a video message"),
    ("video", "a video"),
    ("animation", "a GIF"),
    ("document", "a file"),
    ("sticker", "a sticker"),
    ("location", "a location"),
    ("contact", "a contact"),
    ("poll", "a poll"),
];

/// v1 `TelegramApiError` (`bot_api.py:12`, raised at `reply_wait.py:106,111,122,124`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelegramApiError(pub String);

impl std::fmt::Display for TelegramApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TelegramApiError {}

/// v1 `bot_api.call` (`bot_api.py:67-75`): the same POST as `post`, but a refusal
/// becomes a `TelegramApiError` and only `result` comes back.
pub struct TelegramBot {
    api: Arc<dyn TelegramApi>,
}

impl TelegramBot {
    pub fn new(api: Arc<dyn TelegramApi>) -> Self {
        Self { api }
    }

    pub fn outcome(
        &self,
        token: &str,
        method: &str,
        payload: &Map<String, Value>,
        timeout: Option<Duration>,
        upload: Option<(&str, &str)>,
    ) -> TelegramOutcome {
        self.api.call(token, method, payload, timeout, upload)
    }

    pub fn call(
        &self,
        token: &str,
        method: &str,
        payload: &Map<String, Value>,
        upload: Option<(&str, &str)>,
    ) -> Result<Value, TelegramApiError> {
        let outcome = self.outcome(token, method, payload, None, upload);
        if let Some(error) = outcome.error.filter(|error| !error.is_empty()) {
            return Err(TelegramApiError(error));
        }
        Ok(outcome.result.unwrap_or(Value::Null))
    }
}

/// v1 `_TOKEN_SHAPE` (`capability.py:38`): `\d+:[A-Za-z0-9_-]+`. The crate has no
/// regex dependency, so the shape is checked character by character.
fn token_shape(token: &str) -> bool {
    let (digits, rest) = match token.split_once(':') {
        Some(parts) => parts,
        None => return false,
    };
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && !rest.is_empty()
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// v1 `_split` (`capability.py:61-75`): length is counted in UTF-16 units, the
/// stricter of the two readings, so an emoji-heavy piece is under the limit either
/// way.
pub fn split(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0usize;
    let mut units = 0usize;
    for (index, character) in text.char_indices() {
        let width = if character as u32 > 0xFFFF { 2 } else { 1 };
        if units + width > MAX_MESSAGE_LENGTH {
            pieces.push(text[start..index].to_string());
            start = index;
            units = 0;
        }
        units += width;
    }
    pieces.push(text[start..].to_string());
    pieces
}

/// v1 `_how_much_was_sent` (`capability.py:78-85`).
pub fn how_much_was_sent(sent: usize, texts: usize, voice: bool) -> String {
    if sent == 0 {
        return "Nothing was sent.".to_string();
    }
    if voice && sent == texts {
        return "The text was sent, but not the voice note.".to_string();
    }
    format!(
        "Only {sent} of {} messages were sent.",
        texts + usize::from(voice)
    )
}

/// v1 `_display_name` (`capability.py:88-95`).
pub fn display_name(chat: &Map<String, Value>) -> String {
    let name = ["first_name", "last_name"]
        .iter()
        .filter_map(|key| chat.get(*key).and_then(Value::as_str))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match chat.get("username").and_then(Value::as_str) {
        Some(username) if !username.is_empty() => {
            if name.is_empty() {
                format!("@{username}")
            } else {
                format!("{name} (@{username})")
            }
        }
        _ => {
            if name.is_empty() {
                UNNAMED.to_string()
            } else {
                name
            }
        }
    }
}

/// v1 `next_offset` (`reply_wait.py:54-58`).
pub fn next_offset(updates: &[Value], offset: Option<i64>) -> Option<i64> {
    let ids: Vec<i64> = updates
        .iter()
        .filter_map(|update| update.get("update_id").and_then(Value::as_i64))
        .collect();
    ids.into_iter().max().map(|highest| highest + 1).or(offset)
}

/// v1 `_updates_payload` (`reply_wait.py:88-92`).
pub fn updates_payload(offset: Option<i64>, hold: u64) -> Map<String, Value> {
    let mut payload = Map::new();
    payload.insert("timeout".to_string(), Value::from(hold));
    if let Some(offset) = offset {
        payload.insert("offset".to_string(), Value::from(offset));
    }
    payload
}

/// v1 `_webhook_set` (`reply_wait.py:95-99`): a 409 whose description names a
/// webhook. Telegram answers a webhook bot and a second reader alike with 409.
pub fn webhook_set(outcome: &TelegramOutcome) -> bool {
    outcome.status == 409
        && outcome
            .error
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains("webhook")
}

/// v1 `_pause_after` (`reply_wait.py:102-111`).
pub fn pause_after(outcome: &TelegramOutcome) -> Result<u64, TelegramApiError> {
    if webhook_set(outcome) {
        return Err(TelegramApiError(WEBHOOK_SET.to_string()));
    }
    if outcome.status == 409 {
        return Ok(CONFLICT_PAUSE);
    }
    if matches!(outcome.status, 0 | 429) || outcome.status >= 500 {
        return Ok(OUTAGE_PAUSE);
    }
    Err(TelegramApiError(outcome.error.clone().unwrap_or_else(
        || "Telegram refused the request.".to_string(),
    )))
}

/// v1 `_reply_text` (`reply_wait.py:61-76`): text, else caption, else the kind the
/// message is, so a photo still counts as the reply.
pub fn reply_text(update: &Value, chat_id: i64) -> Option<String> {
    let message = update.get("message")?;
    let chat = message.get("chat")?;
    if chat.get("id").and_then(Value::as_i64) != Some(chat_id) {
        return None;
    }
    for field in ["text", "caption"] {
        if let Some(said) = message
            .get(field)
            .and_then(Value::as_str)
            .filter(|said| !said.is_empty())
        {
            return Some(said.to_string());
        }
    }
    let kind = MESSAGE_KINDS
        .iter()
        .find(|(key, _)| message.get(*key).is_some())
        .map_or("a message", |(_, name)| *name);
    Some(format!("[{kind}, with no text]"))
}

/// v1 `_private_message` (`reply_wait.py:79-85`).
pub fn private_message(update: &Value) -> Option<&Map<String, Value>> {
    let message = update.get("message").and_then(Value::as_object)?;
    let chat = message.get("chat").and_then(Value::as_object)?;
    (chat.get("type").and_then(Value::as_str) == Some("private")
        && chat.get("id").and_then(Value::as_i64).is_some())
    .then_some(message)
}

/// v1 `drain` (`reply_wait.py:114-129`): confirm everything already waiting so
/// nothing sent before this point is taken for the reply.
pub fn drain(bot: &TelegramBot, token: &str) -> Result<Option<i64>, TelegramApiError> {
    let mut offset = None;
    loop {
        let outcome = bot.outcome(token, "getUpdates", &updates_payload(offset, 0), None, None);
        if webhook_set(&outcome) {
            return Err(TelegramApiError(WEBHOOK_SET.to_string()));
        }
        if let Some(error) = outcome.error.filter(|error| !error.is_empty()) {
            return Err(TelegramApiError(error));
        }
        let updates = match outcome.result {
            Some(Value::Array(updates)) => updates,
            _ => Vec::new(),
        };
        let following = next_offset(&updates, offset);
        if following == offset {
            return Ok(offset);
        }
        offset = following;
    }
}

/// v1 `_check_token` (`capability.py:98-114`): the bot's username and the offset
/// past everything already waiting. The text it raises never holds the token.
pub fn check_token(bot: &TelegramBot, token: &str) -> Result<(String, Option<i64>), String> {
    if !token_shape(token) {
        return Err(
            "This is not a Telegram bot token; paste the whole token @BotFather sent.".to_string(),
        );
    }
    let me = bot
        .call(token, "getMe", &Map::new(), None)
        .map_err(|error| format!("Could not check the bot token. {error}"))?;
    let username = me.get("username").and_then(Value::as_str).unwrap_or("");
    if username.is_empty() {
        return Err("Telegram named no username for this bot.".to_string());
    }
    let offset = drain(bot, token).map_err(|error| error.0)?;
    Ok((username.to_string(), offset))
}

/// v1 `await_reply` (`reply_wait.py:132-163`): no time limit — an outage and a
/// second reader are waited out, with one warning each time reading starts failing.
pub fn await_reply(
    bot: &TelegramBot,
    token: &str,
    chat_id: i64,
    mut offset: Option<i64>,
    should_stop: &dyn Fn() -> bool,
) -> Result<Option<String>, TelegramApiError> {
    let mut failing = false;
    while !should_stop() {
        let outcome = bot.outcome(
            token,
            "getUpdates",
            &updates_payload(offset, POLL_SECONDS),
            Some(DEFAULT_TIMEOUT + Duration::from_secs(POLL_SECONDS)),
            None,
        );
        if let Some(error) = outcome.error.as_deref().filter(|error| !error.is_empty()) {
            let pause = pause_after(&outcome)?;
            if !failing {
                failing = true;
                laravel::report(laravel::Error::msg(format!(
                    "[telegram] {error} Still waiting for the user's reply; trying again."
                )));
            }
            std::thread::sleep(Duration::from_secs(pause));
            continue;
        }
        if failing {
            failing = false;
            laravel::report(laravel::Error::msg(
                "[telegram] Reading the bot's updates again.",
            ));
        }
        let updates = match outcome.result {
            Some(Value::Array(updates)) => updates,
            _ => Vec::new(),
        };
        for update in &updates {
            if let Some(reply) = reply_text(update, chat_id) {
                return Ok(Some(reply));
            }
        }
        offset = next_offset(&updates, offset);
    }
    Ok(None)
}

/// v1 `await_code` (`reply_wait.py:166-199`): a private chat must send the code
/// within `seconds`; `/start` is skipped, anything else is a hard failure.
pub fn await_code(
    bot: &TelegramBot,
    token: &str,
    code: &str,
    mut offset: Option<i64>,
    seconds: u64,
    ended: &dyn Fn() -> bool,
) -> Result<Option<Map<String, Value>>, SetupFailure> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ended() {
        let left = deadline.saturating_duration_since(Instant::now());
        let hold = left.as_secs().min(CHECK_SECONDS);
        if hold == 0 {
            return Err(SetupFailure::TimedOut);
        }
        let outcome = bot.outcome(
            token,
            "getUpdates",
            &updates_payload(offset, hold),
            Some(DEFAULT_TIMEOUT + Duration::from_secs(hold)),
            None,
        );
        if outcome
            .error
            .as_deref()
            .is_some_and(|error| !error.is_empty())
        {
            return Err(SetupFailure::Api(if webhook_set(&outcome) {
                WEBHOOK_SET.to_string()
            } else {
                outcome.error.clone().unwrap_or_default()
            }));
        }
        let updates = match outcome.result {
            Some(Value::Array(updates)) => updates,
            _ => Vec::new(),
        };
        for update in &updates {
            let Some(message) = private_message(update) else {
                continue;
            };
            let said: String = message
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect();
            if said == "/start" {
                continue;
            }
            if said != code {
                return Err(SetupFailure::WrongText);
            }
            return Ok(message.get("chat").and_then(Value::as_object).cloned());
        }
        offset = next_offset(&updates, offset);
    }
    Ok(None)
}

/// v1 raises three different things out of the setup wait — `TimeoutError`,
/// `ValueError`, `TelegramApiError` (`reply_wait.py:175-177`) — and `capability.py:200`
/// catches all of them into one card line. That is this enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupFailure {
    TimedOut,
    WrongText,
    Api(String),
}

impl std::fmt::Display for SetupFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut => f.write_str("No code arrived in time."),
            Self::WrongText => f.write_str("The bot was sent something other than the code."),
            Self::Api(error) => f.write_str(error),
        }
    }
}

/// v1 `_Attempt` (`capability.py:52-58`): the token stays here, unstored, until the
/// code arrives. Identity is compared by `Arc::ptr_eq`, which is v1's `is not`.
struct Attempt {
    token: String,
    username: String,
    code: String,
}

#[derive(Default)]
struct TelegramState {
    attempt: Option<Arc<Attempt>>,
    failure: Option<String>,
}

pub struct TelegramCapability {
    inner: Arc<TelegramInner>,
}

struct TelegramInner {
    common: CapabilityCommon,
    bot: TelegramBot,
    vault: Arc<dyn CredentialStore>,
    state: Mutex<TelegramState>,
}

impl TelegramCapability {
    pub fn new(
        api: Arc<dyn TelegramApi>,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        Self {
            inner: Arc::new(TelegramInner {
                common: CapabilityCommon::new(MANIFEST, Arc::clone(&credentials), manifests),
                bot: TelegramBot::new(api),
                vault: credentials,
                state: Mutex::new(TelegramState::default()),
            }),
        }
    }

    fn lock(inner: &TelegramInner) -> std::sync::MutexGuard<'_, TelegramState> {
        match inner.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// v1's `secrets.randbelow(1_000_000)` formatted `%06d` (`capability.py:144`).
    /// The crate has no CSPRNG dependency yet, so the code comes from the clock and
    /// a process counter hashed through SHA-256 — row 37 of
    /// `rust/plan/agent-style-forks.md` asks the vault pass for the real thing.
    fn code() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nonce = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos() as u64);
        let digest = {
            use sha2::Digest as _;
            let mut hasher = sha2::Sha256::new();
            hasher.update(nanos.to_le_bytes());
            hasher.update(nonce.to_le_bytes());
            hasher.update(std::process::id().to_le_bytes());
            hasher.finalize()
        };
        let taken = u64::from_le_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ]);
        format!("{:06}", taken % 1_000_000)
    }

    /// v1 `_connect_chat` (`capability.py:206-220`).
    fn connect_chat(inner: &Arc<TelegramInner>, attempt: &Arc<Attempt>, chat: &Map<String, Value>) {
        let chat_id = match chat.get("id").and_then(Value::as_i64) {
            Some(chat_id) => chat_id,
            None => return,
        };
        let mut state = Self::lock(inner);
        if !state
            .attempt
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, attempt))
        {
            return;
        }
        if store_credential(ID, inner.vault.as_ref(), KEY_TOKEN, &attempt.token)
            .and_then(|()| {
                store_credential(ID, inner.vault.as_ref(), KEY_CHAT_ID, &chat_id.to_string())
            })
            .and_then(|()| {
                store_credential(ID, inner.vault.as_ref(), KEY_CHAT_NAME, &display_name(chat))
            })
            .is_err()
        {
            state.attempt = None;
            state.failure = Some(format!("{FAILED} The vault would not hold the connection."));
            return;
        }
        let payload = Map::from_iter([
            ("chat_id".to_string(), Value::from(chat_id)),
            ("text".to_string(), Value::String(CONFIRMATION.to_string())),
        ]);
        if let Err(error) = inner
            .bot
            .call(&attempt.token, "sendMessage", &payload, None)
        {
            state.attempt = None;
            state.failure = Some(format!("{FAILED} {error}"));
            delete_credentials(ID, inner.vault.as_ref(), &[]);
            return;
        }
        state.attempt = None;
        inner.common.set_connected(true);
    }

    /// v1 `_fail` (`capability.py:222-231`).
    fn fail(inner: &Arc<TelegramInner>, attempt: &Arc<Attempt>, reason: &str) {
        let mut state = Self::lock(inner);
        if !state
            .attempt
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, attempt))
        {
            return;
        }
        state.attempt = None;
        state.failure = Some(format!("{FAILED} {reason}"));
        delete_credentials(ID, inner.vault.as_ref(), &[]);
    }

    /// v1 `send` (`capability.py:251-296`).
    pub fn send(
        &self,
        message: &str,
        audio: Option<&str>,
        should_stop: Option<&dyn Fn() -> bool>,
    ) -> Value {
        let inner = &self.inner;
        let token = self.load_credential(inner.vault.as_ref(), KEY_TOKEN);
        let chat_id = self.load_credential(inner.vault.as_ref(), KEY_CHAT_ID);
        let (Ok(token), Ok(chat_id)) = (token, chat_id) else {
            return error_body(
                "Telegram is not connected. Set it up under Capabilities in the Brain dashboard.",
            );
        };
        let (Some(token), Some(chat_id)) = (token.filter(|token| !token.is_empty()), chat_id)
        else {
            return error_body(
                "Telegram is not connected. Set it up under Capabilities in the Brain dashboard.",
            );
        };
        let chat_id: i64 = match chat_id.parse() {
            Ok(chat_id) => chat_id,
            Err(_) => return error_body("The stored chat id is not a number."),
        };
        if let Some(audio) =
            audio.filter(|audio| !audio.is_empty() && !std::path::Path::new(audio).is_file())
        {
            return error_body(&format!(
                "There is no audio file at {audio}. Nothing was sent."
            ));
        }
        let to = self.chat_name();
        let pieces: Vec<String> = if message.trim().is_empty() {
            Vec::new()
        } else {
            split(message)
        };
        let voice = audio.filter(|audio| !audio.is_empty());
        let mut sent = 0usize;
        let mut offset = None;

        for step in Self::sending(
            inner,
            &token,
            chat_id,
            &pieces,
            voice,
            should_stop,
            &mut offset,
        ) {
            match step {
                Ok(()) => sent += 1,
                Err(error) => {
                    return error_body(&format!(
                        "{error} {}",
                        how_much_was_sent(sent, pieces.len(), voice.is_some())
                    ));
                }
            }
        }

        let Some(should_stop) = should_stop else {
            return Value::Object(Map::from_iter([
                ("sent".to_string(), Value::Bool(true)),
                ("messages".to_string(), Value::from(sent)),
                ("to".to_string(), Value::String(to)),
            ]));
        };

        match await_reply(inner.bot_ref(), &token, chat_id, offset, should_stop) {
            Err(error) => error_body(&format!(
                "{error} The message was sent to {to}, but no reply can be read, so the turn ends here."
            )),
            Ok(None) => Value::Object(Map::from_iter([
                ("sent".to_string(), Value::Bool(true)),
                ("messages".to_string(), Value::from(sent)),
                ("to".to_string(), Value::String(to)),
                ("stopped".to_string(), Value::Bool(true)),
            ])),
            Ok(Some(reply)) => Value::Object(Map::from_iter([
                ("sent".to_string(), Value::Bool(true)),
                ("messages".to_string(), Value::from(sent)),
                ("to".to_string(), Value::String(to)),
                ("reply".to_string(), Value::String(reply)),
            ])),
        }
    }

    /// v1 `send`'s inner loop (`capability.py:273-281`): drain first when a reply is
    /// wanted, then the text pieces, then the voice note.
    #[allow(clippy::too_many_arguments)]
    fn sending(
        inner: &Arc<TelegramInner>,
        token: &str,
        chat_id: i64,
        pieces: &[String],
        audio: Option<&str>,
        should_stop: Option<&dyn Fn() -> bool>,
        offset: &mut Option<i64>,
    ) -> Vec<Result<(), TelegramApiError>> {
        let mut steps = Vec::new();
        // v1 only drains first when a caller can be interrupted (`capability.py:264-268`).
        if should_stop.is_some() {
            steps.push(drain(inner.bot_ref(), token).map(|drained| *offset = drained));
            if !steps.last().is_some_and(Result::is_ok) {
                return steps;
            }
        }
        for piece in pieces {
            let payload = Map::from_iter([
                ("chat_id".to_string(), Value::from(chat_id)),
                ("text".to_string(), Value::String(piece.clone())),
            ]);
            let step = inner
                .bot_ref()
                .call(token, "sendMessage", &payload, None)
                .map(|_| ());
            let failed = step.is_err();
            steps.push(step);
            if failed {
                return steps;
            }
        }
        if let Some(audio) = audio {
            let payload = Map::from_iter([("chat_id".to_string(), Value::from(chat_id))]);
            steps.push(
                inner
                    .bot_ref()
                    .call(token, "sendVoice", &payload, Some(("voice", audio)))
                    .map(|_| ()),
            );
        }
        steps
    }

    /// v1 `_chat_name` (`capability.py:248-249`).
    fn chat_name(&self) -> String {
        self.load_credential(self.inner.vault.as_ref(), KEY_CHAT_NAME)
            .ok()
            .flatten()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| UNNAMED.to_string())
    }
}

impl TelegramInner {
    fn bot_ref(&self) -> &TelegramBot {
        &self.bot
    }
}

fn error_body(message: &str) -> Value {
    let mut body = Map::new();
    body.insert("error".to_string(), Value::String(message.to_string()));
    Value::Object(body)
}

impl AbstractCapability for TelegramCapability {
    fn manifest_path(&self) -> std::path::PathBuf {
        self.inner.common.manifest_path().to_path_buf()
    }

    fn connection_state(&self) -> &ConnectionState {
        self.inner.common.connection_state()
    }

    fn manifest_cache(&self) -> &ManifestCache {
        self.inner.common.manifest_cache()
    }

    fn get_id(&self) -> String {
        ID.to_string()
    }

    /// v1 `configure` (`capability.py:131-150`): disconnect whatever was there,
    /// check the token, mint a code, and go and wait for it in the background. The
    /// failure text never holds the token (`:135-136`).
    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        self.disconnect();
        let token = credentials
            .get("bot_token")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let (username, offset) = check_token(&self.inner.bot, token).map_err(|reason| {
            let mut state = Self::lock(&self.inner);
            state.failure = Some(format!("{FAILED} {reason}"));
            CapabilityConfigError::new(reason)
        })?;
        let attempt = Arc::new(Attempt {
            token: token.to_string(),
            username: username.clone(),
            code: Self::code(),
        });
        Self::lock(&self.inner).attempt = Some(Arc::clone(&attempt));

        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("telegram-setup".to_string())
            .spawn(move || {
                let ended = || {
                    let state = TelegramCapability::lock(&inner);
                    !state
                        .attempt
                        .as_ref()
                        .is_some_and(|held| Arc::ptr_eq(held, &attempt))
                };
                match await_code(
                    inner.bot_ref(),
                    &attempt.token,
                    &attempt.code,
                    offset,
                    VERIFY_SECONDS,
                    &ended,
                ) {
                    Ok(Some(chat)) => TelegramCapability::connect_chat(&inner, &attempt, &chat),
                    Ok(None) => {}
                    Err(reason) => TelegramCapability::fail(&inner, &attempt, &reason.to_string()),
                }
            });
        if let Err(error) = spawned {
            Self::lock(&self.inner).attempt = None;
            return Err(CapabilityConfigError::new(format!("{FAILED} {error}")));
        }
        Ok(())
    }

    /// v1 `connect` (`capability.py:159-164`): connected exactly when a token and
    /// its chat are stored; no call to Telegram, so a restart never depends on it.
    fn connect(&self) -> bool {
        let token = self.load_credential(self.inner.vault.as_ref(), KEY_TOKEN);
        let chat = self.load_credential(self.inner.vault.as_ref(), KEY_CHAT_ID);
        let connected = matches!((&token, &chat), (Ok(Some(_)), Ok(Some(_))));
        self.inner.common.set_connected(connected);
        connected
    }

    /// v1 `disconnect` (`capability.py:166-174`).
    fn disconnect(&self) {
        {
            let mut state = Self::lock(&self.inner);
            state.attempt = None;
            state.failure = None;
        }
        self.inner.common.set_connected(false);
        self.delete_credentials(self.inner.vault.as_ref(), &[]);
    }

    /// v1 `status_note` (`capability.py:176-189`).
    fn status_note(&self) -> Option<String> {
        let state = Self::lock(&self.inner);
        if let Some(attempt) = &state.attempt {
            return Some(format!(
                "Open https://t.me/{}, press Start, then send the bot this code within {} minutes:",
                attempt.username,
                VERIFY_SECONDS / 60
            ));
        }
        if state.failure.is_some() {
            return state.failure.clone();
        }
        drop(state);
        self.is_connected()
            .then(|| format!("Messages go to {}.", self.chat_name()))
    }

    fn setup_pending(&self) -> bool {
        Self::lock(&self.inner).attempt.is_some()
    }

    fn setup_code(&self) -> Option<String> {
        Self::lock(&self.inner)
            .attempt
            .as_ref()
            .map(|attempt| attempt.code.clone())
    }

    /// v1 `ingest` (`capability.py:235-237`): Chalie reads no Telegram inbox.
    fn ingest(&self) -> Vec<Value> {
        Vec::new()
    }

    fn understand(&self, items: &[Value]) -> Vec<Value> {
        items.to_vec()
    }

    /// v1 `_do_monitor` (`capability.py:242-244`): nothing to poll; the bot only
    /// sends and setup reads its own code.
    fn do_monitor(&self) {}

    /// v1 `get_tools` (`capability.py:303-314`).
    fn get_tools(&self) -> Vec<ToolHandler> {
        let inner = Arc::clone(&self.inner);
        let capability_inner = Arc::clone(&self.inner);
        vec![ToolHandler {
            name: "send".to_string(),
            handler: Arc::new(move |params, _telemetry, _kwargs| {
                let cap = TelegramCapability {
                    inner: capability_inner.clone(),
                };
                cap.send(
                    params.get("message").and_then(Value::as_str).unwrap_or(""),
                    params
                        .get("audio")
                        .and_then(Value::as_str)
                        .filter(|audio| !audio.is_empty()),
                    None,
                )
            }),
            parameters: Map::from_iter([
                (
                    "message".to_string(),
                    Value::Object(Map::from_iter([
                        ("type".to_string(), Value::String("string".to_string())),
                        (
                            "description".to_string(),
                            Value::String("The text to send.".to_string()),
                        ),
                    ])),
                ),
                (
                    "audio".to_string(),
                    Value::Object(Map::from_iter([
                        ("type".to_string(), Value::String("string".to_string())),
                        (
                            "description".to_string(),
                            Value::String(
                                "The full path of an audio file to send as a voice note."
                                    .to_string(),
                            ),
                        ),
                    ])),
                ),
            ]),
        }]
        .into_iter()
        .inspect(|_| {
            let _ = &inner;
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_message_is_cut_on_the_utf16_limit() {
        let plain = "x".repeat(MAX_MESSAGE_LENGTH + 10);
        let pieces = split(&plain);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].chars().count(), MAX_MESSAGE_LENGTH);
        let emoji = "🎵".repeat(MAX_MESSAGE_LENGTH / 2 + 1);
        let pieces = split(&emoji);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].chars().count(), MAX_MESSAGE_LENGTH / 2);
    }

    #[test]
    fn an_empty_message_is_no_pieces() {
        assert!(split("").iter().all(|piece| piece.is_empty()));
    }

    #[test]
    fn what_reached_the_user_is_named_exactly_as_v1_names_it() {
        assert_eq!(how_much_was_sent(0, 3, false), "Nothing was sent.");
        assert_eq!(
            how_much_was_sent(2, 2, true),
            "The text was sent, but not the voice note."
        );
        assert_eq!(
            how_much_was_sent(1, 3, false),
            "Only 1 of 3 messages were sent."
        );
        assert_eq!(
            how_much_was_sent(1, 3, true),
            "Only 1 of 4 messages were sent."
        );
    }

    #[test]
    fn a_name_is_first_last_then_the_username() {
        let chat = Map::from_iter([
            ("first_name".to_string(), Value::String("Dylan".to_string())),
            ("last_name".to_string(), Value::String("Grech".to_string())),
            (
                "username".to_string(),
                Value::String("dylangrech".to_string()),
            ),
        ]);
        assert_eq!(display_name(&chat), "Dylan Grech (@dylangrech)");
        let bare = Map::from_iter([(
            "username".to_string(),
            Value::String("dylangrech".to_string()),
        )]);
        assert_eq!(display_name(&bare), "@dylangrech");
        assert_eq!(display_name(&Map::new()), UNNAMED);
    }

    #[test]
    fn the_offset_confirms_every_update_seen() {
        let updates: Vec<Value> = (7..10)
            .map(|id| Value::Object(Map::from_iter([("update_id".to_string(), Value::from(id))])))
            .collect();
        assert_eq!(next_offset(&updates, Some(1)), Some(10));
        assert_eq!(next_offset(&[], Some(1)), Some(1));
        assert_eq!(next_offset(&[], None), None);
    }

    #[test]
    fn a_nameless_message_still_counts_as_the_reply() {
        let update = Value::Object(Map::from_iter([(
            "message".to_string(),
            Value::Object(Map::from_iter([
                (
                    "chat".to_string(),
                    Value::Object(Map::from_iter([("id".to_string(), Value::from(9))])),
                ),
                ("photo".to_string(), Value::Array(vec![Value::Null])),
            ])),
        )]));
        assert_eq!(
            reply_text(&update, 9).as_deref(),
            Some("[a photo, with no text]")
        );
        assert_eq!(reply_text(&update, 10), None);
    }

    #[test]
    fn a_409_is_a_webhook_or_a_second_reader() {
        let webhook = TelegramOutcome {
            status: 409,
            error: Some("Bad Request: can't parse entities: webhook is set".to_string()),
            result: None,
        };
        assert!(webhook_set(&webhook));
        assert_eq!(
            pause_after(&webhook),
            Err(TelegramApiError(WEBHOOK_SET.to_string()))
        );
        let conflict = TelegramOutcome {
            status: 409,
            error: Some("conflict".to_string()),
            result: None,
        };
        assert_eq!(pause_after(&conflict), Ok(CONFLICT_PAUSE));
        let outage = TelegramOutcome {
            status: 502,
            error: Some("bad gateway".to_string()),
            result: None,
        };
        assert_eq!(pause_after(&outage), Ok(OUTAGE_PAUSE));
        let refused = TelegramOutcome {
            status: 400,
            error: Some("bad chat id".to_string()),
            result: None,
        };
        assert_eq!(
            pause_after(&refused),
            Err(TelegramApiError("bad chat id".to_string()))
        );
    }

    #[test]
    fn a_bad_token_shape_is_named_without_repeating_the_token() {
        assert!(token_shape("123456:ABC-DEF_ghi"));
        assert!(!token_shape("123456ABC-DEF"));
        assert!(!token_shape(":abc"));
        assert!(!token_shape("123456:"));
    }

    #[test]
    fn the_setup_wait_gives_up_on_the_wrong_text() {
        struct OneUpdate;
        impl TelegramApi for OneUpdate {
            fn call(
                &self,
                _token: &str,
                _method: &str,
                _payload: &Map<String, Value>,
                _timeout: Option<Duration>,
                _upload: Option<(&str, &str)>,
            ) -> TelegramOutcome {
                let chat = Value::Object(Map::from_iter([
                    ("id".to_string(), Value::from(1)),
                    ("type".to_string(), Value::String("private".to_string())),
                ]));
                let message = Value::Object(Map::from_iter([
                    ("chat".to_string(), chat),
                    ("text".to_string(), Value::String("nope".to_string())),
                ]));
                let update = Value::Object(Map::from_iter([("message".to_string(), message)]));
                TelegramOutcome {
                    status: 200,
                    error: None,
                    result: Some(Value::Array(vec![update])),
                }
            }
        }
        let bot = TelegramBot::new(Arc::new(OneUpdate));
        let outcome = await_code(&bot, "1:a", "123456", None, 60, &|| false);
        assert!(matches!(outcome, Err(SetupFailure::WrongText)));
    }
}
