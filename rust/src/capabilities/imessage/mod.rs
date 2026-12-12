//! iMessage — text the user through the Messages app on this Mac.
//!
//! v1 `backend/capabilities/imessage_capability/` (`capability.py` 237 lines +
//! `availability.py` 15). The user gives one handle — the phone number or Apple ID
//! email they use for iMessage — and every send goes to it: there is no other
//! recipient to choose. Setup hands Messages a confirmation for that handle and
//! stores it only once Messages takes it, so a setup that cannot send keeps nothing
//! (`capability.py:139-152`).
//!
//! Messages is driven through `osascript`. The script is fixed text read from
//! stdin; the handle, the message and the audio path reach it as `argv`, so nothing
//! the user or the model writes ever becomes part of the script
//! (`capability.py:92-98`). That split is why the handover is a seam
//! ([`super::ports::AppleScript`]) carrying `script` and `args` apart, and why the
//! script below is a `const` rather than a format.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::agent::capability::{
    AbstractCapability, CapabilityConfigError, ConnectionState, CredentialStore, ManifestCache,
    ManifestSource, ToolHandler,
};

use super::base::{CapabilityCommon, given_field, string_fields, text_field};
use super::ports::{AppleScript, AppleScriptFailure, ScriptOutcome};

/// v1 `availability.APPLE_ONLY` (`availability.py:17`), the one sentence every
/// caller — capability, setup, tool, discovery — reads so they always agree.
pub const APPLE_ONLY: &str =
    "iMessage is Apple-only: it works only when Chalie runs on a Mac, through the Messages app.";

/// v1 `_MANIFEST_PATH` (`capability.py:27`).
pub const MANIFEST: &str = "imessage_capability/manifest.yaml";

/// v1 `_K_HANDLE` (`capability.py:41`).
pub const KEY_HANDLE: &str = "imessage:handle";

/// v1 `_SEND_TIMEOUT_SECONDS` (`capability.py:45`) — long enough for the first
/// send, which waits while macOS asks whether the app may control Messages.
pub const SEND_TIMEOUT_SECONDS: u64 = 60;

/// v1 `_NOT_PERMITTED` (`capability.py:48`), AppleScript's "not allowed to send
/// Apple events" number, written out as text because some locales render its minus
/// sign as a character that is not `-`.
pub const NOT_PERMITTED: &str = "-1743";

/// v1 `_RESULT_TAG` (`capability.py:51`) — the tag that makes the one result line
/// recognisable as the script's own answer.
pub const RESULT_TAG: &str = "CHALIE_IMESSAGE";

/// v1 `_FAILED` (`capability.py:30`).
pub const FAILED: &str = "Could not connect iMessage, please try again.";

/// v1 `_CONFIRMATION` (`capability.py:31`), the message setup sends first.
pub const CONFIRMATION: &str = "Chalie is connected. Its messages will come to this conversation.";

/// v1 `_NO_HANDLE` (`capability.py:32`).
pub const NO_HANDLE: &str = "Enter the phone number or Apple ID email you use for iMessage.";

/// v1 `_NOT_CONNECTED` (`capability.py:33`).
pub const NOT_CONNECTED: &str =
    "iMessage is not connected. Set it up under Capabilities in the Brain dashboard.";

/// v1 `_AUTOMATION_HINT` (`capability.py:34-37`).
pub const AUTOMATION_HINT: &str = "Allow the app that runs Chalie (Terminal, or the Chalie app) to control Messages in System Settings → Privacy & Security → Automation.";

/// v1 `availability.AVAILABLE = sys.platform == "darwin"` (`availability.py:15`).
/// The platform is known when v2 is compiled, so this is a compile-time fact rather
/// than a runtime probe — row 38 of `rust/plan/agent-style-forks.md`.
pub fn available() -> bool {
    cfg!(target_os = "macos")
}

/// v1 `_SEND_SCRIPT` (`capability.py:57-88`) verbatim, tag and all. The phase says
/// how far the send got — nothing handed over, the first part being handed over, or
/// the text taken and the voice note failing — and the error number is written out
/// by hand for the minus-sign reason above.
pub const SEND_SCRIPT: &str = r#"on run argv
    set thePhase to "before_send"
    try
        set theHandle to item 1 of argv
        set theMessage to item 2 of argv
        set theFilePath to item 3 of argv
        if theFilePath is not "" then set theFile to POSIX file theFilePath as alias
        tell application "Messages"
            set targetService to first service whose service type is iMessage
            set targetBuddy to buddy theHandle of targetService
            if theMessage is not "" then
                set thePhase to "after_send"
                send theMessage to targetBuddy
                set thePhase to "after_text"
            end if
            if theFilePath is not "" then
                if thePhase is "before_send" then set thePhase to "after_send"
                send theFile to targetBuddy
            end if
        end tell
        return "CHALIE_IMESSAGE" & tab & "ok"
    on error errorMessage number errorNumber
        return "CHALIE_IMESSAGE" & tab & "failed" & tab & thePhase & tab & (my asciiNumber(errorNumber)) & tab & errorMessage
    end try
end run

on asciiNumber(n)
    if n < 0 then return "-" & ((0 - n) as text)
    return n as text
end asciiNumber
"#;

/// v1's three phases (`capability.py:60`, `:67`, `:70`, read back at `:129-137`).
/// A named type, because "which phase" decides whether anything may have been sent
/// and an `if` chain over three strings is where that gets lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    BeforeSend,
    AfterSend,
    AfterText,
}

impl Phase {
    fn parse(text: &str) -> Option<Phase> {
        match text {
            "before_send" => Some(Phase::BeforeSend),
            "after_send" => Some(Phase::AfterSend),
            "after_text" => Some(Phase::AfterText),
            _ => None,
        }
    }

    /// v1's per-phase wording (`capability.py:129-137`).
    fn why(&self, message: &str, number: &str) -> String {
        match self {
            Phase::BeforeSend => {
                format!(
                    "Messages could not send the message: {message} ({number}). Nothing was sent."
                )
            }
            Phase::AfterSend => {
                format!(
                    "Messages failed while sending: {message} ({number}). The message may have been sent."
                )
            }
            Phase::AfterText => format!(
                "Messages failed while sending the voice note: {message} ({number}). \
                 The text was sent; the voice note may not have been."
            ),
        }
    }
}

/// v1 `_outcome` (`capability.py:117-139`): read the one result line the script
/// returns. `None` means Messages took them, otherwise why not — saying so whenever
/// something may have been sent anyway.
pub fn outcome(done: &ScriptOutcome) -> Option<String> {
    let line = done.stdout.trim();
    let tag = format!("{RESULT_TAG}\t");
    if !line.starts_with(tag.as_str()) {
        let detail = non_empty(done.stderr.trim())
            .or_else(|| non_empty(line))
            .unwrap_or_else(|| format!("osascript exited with code {}.", done.status));
        if detail.contains(NOT_PERMITTED) {
            return Some(AUTOMATION_HINT.to_string());
        }
        return Some(format!(
            "Messages gave no clear answer, so the message may have been sent. {detail}"
        ));
    }

    // v1 `line.split("\t", 4)` — at most five fields.
    let fields: Vec<&str> = line.splitn(5, '\t').collect();
    if fields.get(1..) == Some(&["ok"][..]) {
        return None;
    }
    if fields.len() == 5 && fields[1] == "failed" {
        let (phase, number, message) = (fields[2], fields[3], fields[4]);
        if number == NOT_PERMITTED {
            return Some(AUTOMATION_HINT.to_string());
        }
        return Some(match Phase::parse(phase) {
            Some(phase) => phase.why(message, number),
            None => UNRECOGNISED.to_string(),
        });
    }
    Some(UNRECOGNISED.to_string())
}

/// v1's last line of `_outcome` (`capability.py:139`).
pub const UNRECOGNISED: &str =
    "Messages gave an answer Chalie does not understand, so the message may have been sent.";

fn non_empty(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

/// v1 `_hand_to_messages` (`capability.py:91-115`): hand `text`, then the file at
/// `attachment`, to Messages for `handle`; an empty one is not sent.
pub fn hand_to_messages(
    script: &dyn AppleScript,
    handle: &str,
    text: &str,
    attachment: &str,
) -> Option<String> {
    if !available() {
        return Some(APPLE_ONLY.to_string());
    }
    match script.run(
        SEND_SCRIPT,
        &[handle, text, attachment],
        Duration::from_secs(SEND_TIMEOUT_SECONDS),
    ) {
        // v1 `except FileNotFoundError` (`capability.py:100-102`).
        Err(AppleScriptFailure::NotFound) => Some(
            "osascript was not found, so Chalie cannot reach Messages. Nothing was sent."
                .to_string(),
        ),
        // v1 `except subprocess.TimeoutExpired` (`capability.py:104-110`).
        Err(AppleScriptFailure::TimedOut) => Some(format!(
            "Messages did not answer within {SEND_TIMEOUT_SECONDS} seconds, so the message may \
             have been sent. If macOS is asking whether the app that runs Chalie may control \
             Messages, allow it."
        )),
        Ok(done) => outcome(&done),
    }
}

pub struct ImessageCapability {
    inner: Arc<ImessageInner>,
}

struct ImessageInner {
    common: CapabilityCommon,
    script: Arc<dyn AppleScript>,
    vault: Arc<dyn CredentialStore>,
    /// v1 `self._failure` (`capability.py:134`): why the last setup failed.
    failure: Mutex<Option<String>>,
}

impl ImessageInner {
    /// v1 `self._failure = …` / `= None`. Poisoned means another thread panicked
    /// while writing it, not that the value is wrong, so the value is kept.
    fn set_failure(&self, reason: Option<&str>) {
        let mut held = match self.failure.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        *held = reason.map(str::to_string);
    }

    fn failure(&self) -> Option<String> {
        match self.failure.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// v1 `self.load_credential(_K_HANDLE)` (`base.py:110-125`): a store that fails
    /// is reported and reads as "no handle", never as a crash. W1's
    /// `AbstractCapability::load_credential` (`agent/capability.rs:331-350`) is the
    /// same call with the id taken from `get_id()`; the inner has no trait identity,
    /// so the id is the literal v1 uses.
    fn handle(&self) -> Option<String> {
        match self.vault.get_encrypted("imessage", KEY_HANDLE) {
            Ok(Some(handle)) if !handle.is_empty() => Some(handle),
            Ok(_) => None,
            Err(error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[imessage] load_credential({KEY_HANDLE:?}) failed (returning None): {error}"
                )));
                None
            }
        }
    }

    /// v1 `send` (`capability.py:196-211`): the message first, then the audio file
    /// as a voice note; a blank message is not sent. Success names the handle in
    /// `to`, failure is an `error` text. One body, reached both from the capability
    /// and from the tool table, so the two can never drift.
    fn send(&self, message: &str, audio: Option<&str>) -> Value {
        let Some(handle) = self.handle() else {
            // v1 returns `_NOT_CONNECTED` when no handle is stored
            // (`capability.py:198-199`); a locked vault reaches here the same way —
            // row 39 of `rust/plan/agent-style-forks.md`.
            return body("error", NOT_CONNECTED);
        };
        let note = audio.filter(|path| !path.is_empty());
        // v1 `os.path.isfile(audio)` (`capability.py:200-201`).
        if let Some(path) = note.filter(|path| !Path::new(path).is_file()) {
            return body(
                "error",
                &format!("There is no audio file at {path}. Nothing was sent."),
            );
        }
        let text = if message.trim().is_empty() {
            ""
        } else {
            message
        };
        match hand_to_messages(
            self.script.as_ref(),
            &handle,
            text,
            note.unwrap_or_default(),
        ) {
            Some(error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[imessage] Send failed: {error}"
                )));
                body("error", &error)
            }
            None => body("to", &handle),
        }
    }
}

impl ImessageCapability {
    pub fn new(
        script: Arc<dyn AppleScript>,
        credentials: Arc<dyn CredentialStore>,
        manifests: Arc<dyn ManifestSource>,
    ) -> Self {
        Self {
            inner: Arc::new(ImessageInner {
                common: CapabilityCommon::new(MANIFEST, Arc::clone(&credentials), manifests),
                script,
                vault: credentials,
                failure: Mutex::new(None),
            }),
        }
    }

    /// v1 `send` (`capability.py:196-211`) — the capability's public entry to the
    /// one send body on the inner.
    pub fn send(&self, message: &str, audio: Option<&str>) -> Value {
        self.inner.send(message, audio)
    }
}

fn body(key: &str, value: &str) -> Value {
    let mut map = Map::new();
    map.insert(key.to_string(), Value::String(value.to_string()));
    Value::Object(map)
}

/// v1's one tool dict (`capability.py:214-236`): `name`, `description`,
/// `parameters`, `handler`, `timeout`. W1's `ToolHandler` keeps only the three the
/// dispatch path reads, so the display text and the timeout ride on this table —
/// row 35 of `rust/plan/agent-style-forks.md`.
pub struct ImessageTool {
    pub name: &'static str,
    /// v1 card text and the v1 tool timeout; the wave that renders the capability card and
    /// runs a tool with its timeout reads them. Until then nothing does.
    #[allow(dead_code)]
    pub description: &'static str,
    #[allow(dead_code)]
    pub timeout_seconds: u64,
    pub parameters: Map<String, Value>,
    run: fn(&Arc<ImessageInner>, &Map<String, Value>) -> Value,
}

/// v1 `_th_send` (`capability.py:214-216`): the two text params straight to the
/// one send body — `ImessageInner::send` — which the capability also calls.
fn tool_send(inner: &Arc<ImessageInner>, params: &Map<String, Value>) -> Value {
    let audio = text_field(params, "audio");
    inner.send(
        &text_field(params, "message"),
        (!audio.is_empty()).then_some(audio.as_str()),
    )
}

/// v1 `get_tools()` (`capability.py:214-236`).
pub fn tool_specs() -> Vec<ImessageTool> {
    vec![ImessageTool {
        name: "send",
        description: "Hand the user an iMessage through Messages: plain text, a voice note, or both.",
        timeout_seconds: SEND_TIMEOUT_SECONDS,
        parameters: string_fields(&[
            ("message", "The text to send."),
            (
                "audio",
                "The full path of an audio file to send as a voice note.",
            ),
        ]),
        run: tool_send,
    }]
}

impl AbstractCapability for ImessageCapability {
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
        "imessage".to_string()
    }

    /// v1 `unavailable_reason` (`capability.py:136-137`), which reads
    /// `availability.AVAILABLE` so the card, the setup and the tool all agree.
    fn unavailable_reason(&self) -> Option<String> {
        (!available()).then(|| APPLE_ONLY.to_string())
    }

    /// v1 `configure` (`capability.py:139-155`): every setup starts afresh, so the
    /// old connection ends first; a failure keeps nothing and says why.
    fn configure(&self, credentials: &Map<String, Value>) -> Result<(), CapabilityConfigError> {
        self.disconnect();
        let handle = given_field(credentials, "handle");
        // v1 `error = _hand_to_messages(handle, _CONFIRMATION) if handle else _NO_HANDLE`
        // (`capability.py:144`).
        let error = if handle.is_empty() {
            Some(NO_HANDLE.to_string())
        } else {
            hand_to_messages(self.inner.script.as_ref(), &handle, CONFIRMATION, "")
        };
        let Some(error) = error else {
            return self.take(handle);
        };
        self.inner.set_failure(Some(&format!("{FAILED} {error}")));
        laravel::report(laravel::Error::msg(format!(
            "[imessage] Could not connect: {error}"
        )));
        Err(CapabilityConfigError::new(error))
    }

    /// v1 `connect` (`capability.py:157-163`): connected exactly when a handle is
    /// stored and this is a Mac. Nothing is sent, so a restart never depends on
    /// Messages answering.
    fn connect(&self) -> bool {
        let stored = self.load_credential(self.inner.vault.as_ref(), KEY_HANDLE);
        let connected = available() && stored.ok().flatten().is_some_and(|h| !h.is_empty());
        self.inner.common.set_connected(connected);
        connected
    }

    /// v1 `disconnect` (`capability.py:165-169`).
    fn disconnect(&self) {
        self.inner.set_failure(None);
        self.inner.common.set_connected(false);
        self.delete_credentials(self.inner.vault.as_ref(), &[]);
    }

    /// v1 `status_note` (`capability.py:171-177`): why the last setup failed, or
    /// where messages go.
    fn status_note(&self) -> Option<String> {
        if let Some(failure) = self.inner.failure() {
            return Some(failure);
        }
        if !self.is_connected() {
            return None;
        }
        self.load_credential(self.inner.vault.as_ref(), KEY_HANDLE)
            .ok()
            .flatten()
            .filter(|handle| !handle.is_empty())
            .map(|handle| format!("Messages go to {handle}."))
    }

    /// v1 `ingest` (`capability.py:182-184`): Chalie reads no iMessage inbox.
    fn ingest(&self) -> Vec<Value> {
        Vec::new()
    }

    fn understand(&self, items: &[Value]) -> Vec<Value> {
        items.to_vec()
    }

    /// v1 `_do_monitor` (`capability.py:190-192`): nothing to poll, Chalie only
    /// sends.
    fn do_monitor(&self) {}

    fn get_tools(&self) -> Vec<ToolHandler> {
        tool_specs()
            .into_iter()
            .map(|tool| {
                let inner = Arc::clone(&self.inner);
                ToolHandler {
                    name: tool.name.to_string(),
                    handler: Arc::new(move |params, _telemetry, _kwargs| {
                        (tool.run)(&inner, params)
                    }),
                    parameters: tool.parameters,
                }
            })
            .collect()
    }
}

impl ImessageCapability {
    /// The success half of `configure`: store the handle and connect
    /// (`capability.py:152-154`).
    fn take(&self, handle: String) -> Result<(), CapabilityConfigError> {
        self.store_credential(self.inner.vault.as_ref(), KEY_HANDLE, &handle)?;
        self.inner.common.set_connected(true);
        laravel::report(laravel::Error::msg("[imessage] Connected."));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultError;

    struct RecordingScript {
        answers: Mutex<Vec<Result<ScriptOutcome, AppleScriptFailure>>>,
        seen: Mutex<Vec<Vec<String>>>,
    }

    impl RecordingScript {
        fn new(answers: Vec<Result<ScriptOutcome, AppleScriptFailure>>) -> Self {
            Self {
                answers: Mutex::new(answers),
                seen: Mutex::new(Vec::new()),
            }
        }
    }

    impl AppleScript for RecordingScript {
        fn run(
            &self,
            script: &str,
            args: &[&str],
            _timeout: Duration,
        ) -> Result<ScriptOutcome, AppleScriptFailure> {
            assert_eq!(script, SEND_SCRIPT, "the script is never rebuilt per call");
            self.seen
                .lock()
                .unwrap()
                .push(args.iter().map(|a| (*a).to_string()).collect());
            let mut answers = self.answers.lock().unwrap();
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            }
        }
    }

    struct PlainVault {
        stored: Mutex<Vec<(String, String)>>,
    }

    impl PlainVault {
        fn new() -> Self {
            Self {
                stored: Mutex::new(Vec::new()),
            }
        }
    }

    impl CredentialStore for PlainVault {
        fn set_encrypted(&self, tool: &str, key: &str, value: &str) -> Result<(), VaultError> {
            self.stored
                .lock()
                .unwrap()
                .push((key.to_string(), value.to_string()));
            let _ = tool;
            Ok(())
        }
        fn get_encrypted(&self, _: &str, key: &str) -> Result<Option<String>, VaultError> {
            Ok(self
                .stored
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(held, _)| held == key)
                .map(|(_, value)| value.clone()))
        }
        fn delete_all(&self, _: &str, _: &[String]) -> Result<(), VaultError> {
            self.stored.lock().unwrap().clear();
            Ok(())
        }
    }

    struct NoManifests;
    impl ManifestSource for NoManifests {
        fn read(&self, _: &Path) -> Result<Value, std::io::Error> {
            Err(std::io::Error::other("none"))
        }
    }

    fn tagged(answer: &str) -> ScriptOutcome {
        ScriptOutcome {
            stdout: format!("{RESULT_TAG}\t{answer}"),
            stderr: String::new(),
            status: 0,
        }
    }

    fn capability(script: Arc<RecordingScript>) -> ImessageCapability {
        ImessageCapability::new(script, Arc::new(PlainVault::new()), Arc::new(NoManifests))
    }

    #[test]
    fn the_ok_line_means_messages_took_it() {
        assert_eq!(outcome(&tagged("ok")), None);
    }

    #[test]
    fn each_phase_says_exactly_what_v1_says() {
        let before = outcome(&tagged("failed\tbefore_send\t-1712\tno buddy"));
        assert_eq!(
            before,
            Some(
                "Messages could not send the message: no buddy (-1712). Nothing was sent."
                    .to_string()
            )
        );
        let after = outcome(&tagged("failed\tafter_send\t-1708\tgone"));
        assert_eq!(
            after,
            Some(
                "Messages failed while sending: gone (-1708). The message may have been sent."
                    .to_string()
            )
        );
        let voice = outcome(&tagged("failed\tafter_text\t-1700\tno file"));
        assert_eq!(
            voice,
            Some(
                "Messages failed while sending the voice note: no file (-1700). \
                 The text was sent; the voice note may not have been."
                    .to_string()
            )
        );
    }

    #[test]
    fn the_automation_number_is_the_settings_hint_whatever_the_phase() {
        assert_eq!(
            outcome(&tagged(&format!(
                "failed\tafter_send\t{NOT_PERMITTED}\tdenied"
            ))),
            Some(AUTOMATION_HINT.to_string())
        );
    }

    #[test]
    fn an_untagged_answer_warns_that_maybe_it_sent_it() {
        let done = ScriptOutcome {
            stdout: String::new(),
            stderr: "xcode-select: no Messages".into(),
            status: 1,
        };
        let why = outcome(&done).unwrap_or_default();
        assert!(
            why.starts_with("Messages gave no clear answer, so the message may have been sent.")
        );
        assert!(why.contains("xcode-select: no Messages"));
    }

    #[test]
    fn a_denied_untagged_answer_still_reads_as_the_hint() {
        let done = ScriptOutcome {
            stdout: String::new(),
            stderr: format!("error {NOT_PERMITTED}"),
            status: 1,
        };
        assert_eq!(outcome(&done), Some(AUTOMATION_HINT.to_string()));
    }

    #[test]
    fn nothing_at_all_names_the_exit_code() {
        let done = ScriptOutcome {
            stdout: String::new(),
            stderr: String::new(),
            status: 2,
        };
        assert!(
            outcome(&done)
                .unwrap_or_default()
                .contains("osascript exited with code 2.")
        );
    }

    #[test]
    fn an_unparseable_failure_line_is_the_honest_line() {
        assert_eq!(
            outcome(&tagged("failed\tmiddle\t-1\t?")),
            Some(UNRECOGNISED.to_string())
        );
    }

    #[test]
    fn the_script_and_the_values_never_mix() {
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged("ok"))]));
        let why = hand_to_messages(
            script.as_ref(),
            "+35699999999",
            "; tell app \"x\"",
            "/tmp/a.m4a",
        );
        assert_eq!(why, None);
        let seen = script.seen.lock().unwrap();
        assert_eq!(*seen, [["+35699999999", "; tell app \"x\"", "/tmp/a.m4a"]]);
    }

    #[test]
    fn a_missing_binary_or_a_timeout_says_whether_it_may_have_sent() {
        let missing = Arc::new(RecordingScript::new(vec![Err(
            AppleScriptFailure::NotFound,
        )]));
        let why = hand_to_messages(missing.as_ref(), "+356", "hi", "").unwrap_or_default();
        assert_eq!(
            why,
            "osascript was not found, so Chalie cannot reach Messages. Nothing was sent."
        );
        let slow = Arc::new(RecordingScript::new(vec![Err(
            AppleScriptFailure::TimedOut,
        )]));
        let why = hand_to_messages(slow.as_ref(), "+356", "hi", "").unwrap_or_default();
        assert!(why.contains("Messages did not answer within 60 seconds"));
        assert!(why.contains("so the message may have been sent"));
    }

    #[test]
    fn a_setup_that_cannot_send_keeps_nothing() {
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged(&format!(
            "failed\tbefore_send\t{NOT_PERMITTED}\tdenied"
        )))]));
        let vault = Arc::new(PlainVault::new());
        let cap = ImessageCapability::new(script, vault.clone(), Arc::new(NoManifests));
        let mut credentials = Map::new();
        credentials.insert(
            "handle".to_string(),
            Value::String("+35699999999".to_string()),
        );
        let error = cap
            .configure(&credentials)
            .err()
            .map(|error| error.message)
            .unwrap_or_default();
        // v1 `_configure` (`capability.py:144-152`) puts the mapped reason in the config
        // error, not AppleScript's raw detail: -1743 becomes the automation hint.
        assert!(error.contains(AUTOMATION_HINT), "got {error}");
        assert!(
            vault.stored.lock().unwrap().is_empty(),
            "a failed setup stores no handle"
        );
        assert!(!cap.is_connected());
        assert_eq!(
            cap.status_note(),
            Some(format!("{FAILED} {AUTOMATION_HINT}"))
        );
    }

    #[test]
    fn no_handle_is_asked_for_before_anything_is_sent() {
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged("ok"))]));
        let cap = capability(script.clone());
        let error = cap
            .configure(&Map::new())
            .err()
            .map(|error| error.message)
            .unwrap_or_default();
        assert_eq!(error, NO_HANDLE);
        assert!(
            script.seen.lock().unwrap().is_empty(),
            "nothing reaches Messages"
        );
    }

    #[test]
    fn a_store_without_a_handle_never_thinks_it_is_connected() {
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged("ok"))]));
        let cap = capability(script);
        assert!(!cap.connect());
    }

    #[test]
    fn a_missing_audio_file_is_named_and_nothing_is_sent() {
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged("ok"))]));
        let vault = Arc::new(PlainVault::new());
        vault
            .stored
            .lock()
            .unwrap()
            .push((KEY_HANDLE.to_string(), "+35699999999".to_string()));
        let cap = ImessageCapability::new(
            Arc::clone(&script) as Arc<dyn AppleScript>,
            vault,
            Arc::new(NoManifests),
        );
        let reply = cap.send("hello", Some("/definitely/not/here.m4a"));
        assert_eq!(
            reply["error"],
            "There is no audio file at /definitely/not/here.m4a. Nothing was sent."
        );
        assert!(script.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn the_tool_table_is_the_v1_one_tool() {
        let names: Vec<&str> = tool_specs().into_iter().map(|tool| tool.name).collect();
        assert_eq!(names, ["send"]);
        assert_eq!(tool_specs()[0].timeout_seconds, SEND_TIMEOUT_SECONDS);
    }

    #[test]
    fn a_capability_that_cannot_run_is_said_before_the_tool_is_offered() {
        if available() {
            return;
        }
        let script = Arc::new(RecordingScript::new(vec![Ok(tagged("ok"))]));
        let cap = capability(script);
        assert_eq!(cap.unavailable_reason().as_deref(), Some(APPLE_ONLY));
    }
}
