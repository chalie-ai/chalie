// v1: backend/exceptions/ (`__init__.py` 71 + `chalie_exception.py` 31 +
// `exception.py` 208) — only the members the step loop raises or catches.
//
// v1's hierarchy is `ChalieException` → {ProviderError → {ContextLimit,
// ProviderResponseError → {ProviderTimeoutError, RateLimitError,
// ProviderRetriesExhaustedError}}, StepCapExceeded, RunAwayLoop,
// EmptyCompletionLoop, CompactionFailed, AgentStopped, VaultLockedError,
// ConflictError → ThreadArchived}. Rust has no catchable class hierarchy, so the
// loop's failure set is one closed enum: the retry policy in `send_fitting` and
// the terminal stamp in `drive` both branch on it, and it is a closed vocabulary
// (code-style's allowed case for a type tag), not behaviour-by-kind dispatch.

/// v1 `exceptions.ContextLimit` — its `mp` field is dropped: in Rust the turn
/// already owns the state the recovery path reads, and v1 only ever reads
/// `limit.window`/`limit.measured` back out of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextLimit {
    pub message: String,
    pub window: i64,
    pub measured: i64,
    pub provider: String,
    pub model: String,
}

impl std::fmt::Display for ContextLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// v1 `exceptions.ProviderResponseError` and its `ProviderTimeoutError` /
/// `RateLimitError` / `ProviderRetriesExhaustedError` children. The children
/// differ only in which code path raised them, and the loop's one real branch is
/// "do not resend this one", so the parent's shape carries all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderFault {
    pub message: String,
    pub response_code: i64,
    pub provider: String,
}

impl std::fmt::Display for ProviderFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// v1 `_TurnCancelled` — raised internally when a cancel request is observed
/// mid-turn and caught by `_drive` to stamp the execution CANCELLED. It never
/// leaves the module in v1; `pub(crate)` is the same reach here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnCancelled;

/// Everything a turn can end on. The three arms the loop handles specially are
/// `ContextLimit` (recover, up to the recovery limit), `ProviderFault` that is
/// not a limit or a timeout (resend with the waits table) and `Cancelled`
/// (stamp CANCELLED, not CRASHED).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TurnFailure {
    /// v1 `_TurnCancelled`.
    Cancelled,
    /// v1 `exceptions.StepCapExceeded` — `_drive` stamps the turn CRASHED.
    StepCapExceeded(String),
    /// v1 `exceptions.RunAwayLoop`.
    RunAwayLoop(String),
    /// v1 `exceptions.EmptyCompletionLoop`.
    EmptyCompletionLoop(String),
    /// v1 `exceptions.CompactionFailed`.
    CompactionFailed(String),
    /// v1 `exceptions.ContextLimit`, re-raised once the recovery limit is spent.
    ContextLimit(ContextLimit),
    /// v1 `exceptions.ProviderRetriesExhaustedError` (and the timeout / rate
    /// limit paths that reach the caller as a provider error).
    Provider(ProviderFault),
    /// v1 `exceptions.VaultLockedError`.
    VaultLocked(String),
    /// v1 `exceptions.AgentStopped`.
    AgentStopped(String),
    /// v1 `exceptions.ThreadArchived`.
    ThreadArchived { channel: String, turn_id: i64 },
    /// v1's uncaught `Exception` path in `_drive`, which stamps CRASHED with
    /// `str(exc)` as the stop reason.
    Other(String),
}

impl TurnFailure {
    /// v1 raises a plain `RuntimeError`/`ValueError` when a collaborator is
    /// missing or a row is gone; `_drive` stamps that CRASHED with the message
    /// as the stop reason, which is what `Other` carries.
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }

    /// v1 `ThreadArchived.__init__`'s message — the text the caller reads.
    pub const THREAD_ARCHIVED_MESSAGE: &str = "This thread is archived. Restore it to continue.";

    pub const VAULT_LOCKED_MESSAGE: &str =
        "Vault is locked — a turn may not open while the vault is sealed";

    /// v1 `ProviderRetriesExhaustedError`'s user-facing message.
    pub const RETRIES_EXHAUSTED_MESSAGE: &str =
        "The AI provider failed to respond after several attempts. Please try again in a moment.";

    /// v1: the two provider faults that are re-raised instead of resent
    /// (`_send_with_retry`'s `except (ContextLimit, ProviderTimeoutError): raise`).
    pub fn is_never_resent(&self) -> bool {
        matches!(
            self,
            Self::ContextLimit(_)
                | Self::Provider(ProviderFault {
                    response_code: 408,
                    ..
                })
        )
    }

    /// The message `_drive` stores as the execution's `stop_reason`.
    pub fn stop_reason(&self) -> String {
        match self {
            Self::Cancelled => String::new(),
            Self::StepCapExceeded(m)
            | Self::RunAwayLoop(m)
            | Self::EmptyCompletionLoop(m)
            | Self::CompactionFailed(m)
            | Self::VaultLocked(m)
            | Self::AgentStopped(m)
            | Self::Other(m) => m.clone(),
            Self::ContextLimit(limit) => limit.message.clone(),
            Self::Provider(fault) => fault.message.clone(),
            Self::ThreadArchived { .. } => Self::THREAD_ARCHIVED_MESSAGE.to_string(),
        }
    }
}

impl std::fmt::Display for TurnFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.stop_reason())
    }
}

impl std::error::Error for TurnFailure {}
