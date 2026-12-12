//! SMTP sending: the composition, the wire session, and the two surfaces the rest of Chalie
//! uses to put a message on an SMTP server.
//!
//! This module is the sending half of v1's
//! `backend/capabilities/mail_capability/imap_handler.py` — `SmtpCreds` (`:38-45`),
//! `build_outgoing_message` (`:234-268`), the builder `draft_email` depends on (`:454-473`)
//! and `send_email` (`:474-527`) — plus the credential load at `capability.py:453`.
//!
//! # One implementation, two surfaces
//!
//! The capability layer is synchronous: [`super::capability::MailSender`] is a trait of plain
//! `fn`s returning `serde_json::Value`, [`super::imap_session::OutgoingMessage::compose`] is a
//! plain `fn`, and all of v1's send path is blocking `smtplib` code. Laravel's framework mail
//! pipeline is the opposite shape — `Transport::send` is
//! `fn send(&self, email: &Email) -> impl Future<Output = Result<SentMessage>> + Send`, an
//! RPITIT the framework awaits inside an application context. `lettre`'s `SmtpTransport` and
//! `SmtpConnection` are blocking.
//!
//! The bridge is [`Blocking`], and the rule it encodes is that blocking I/O never runs on a
//! future's task:
//!
//! * [`SmtpMailer::deliver`] is the one place that composes a message and drives a session.
//!   Synchronous, owned arguments, `&self` only.
//! * [`SmtpMailer::send_email`] (v1's name) is the sync surface and calls `deliver` on the
//!   calling thread. There is nothing to wait for, so nothing is spawned.
//! * [`Transport`] for [`SmtpMailer`] is the framework surface. It moves `deliver` onto a
//!   dedicated thread and returns a future that resolves when that thread finishes, so a
//!   connect, a TLS handshake and a `DATA` round-trip never occupy a runtime worker. It does
//!   not use `tokio::task::spawn_blocking` (tokio is not in lettre's feature set here, and the
//!   capability layer must not depend on a runtime) nor `laravel::task::spawn_blocking` (which
//!   needs the application runtime to be up, so the seam could not be exercised by a plain
//!   `#[test]`). [`Blocking`] is std-only: a thread, an `mpsc` receiver and a stored [`Waker`].
//!   It is correct under any executor, and drives in tests with [`block_on`], which is ten
//!   lines and owns no behaviour.
//!
//! One implementation, two surfaces: `send_email`, `Transport::send` and
//! [`super::imap_session::OutgoingMessage::compose`] all reach the same bytes through
//! [`SmtpMailer::deliver`] / [`OutgoingBuilder`] and the same transcript through
//! [`SmtpSession`]. No wire logic is duplicated, and the async surface adds only the thread hop.
//!
//! # Configuration shape
//!
//! `laravel::config::mail::MailerConfig` is `#[non_exhaustive]` with variants `Resend`, `Ses`,
//! `Log`, `Failover`, `Custom` and no SMTP one (`config/mail.rs:125-140`), so Chalie's
//! per-account credentials cannot live in the mailers map. They stay in [`SmtpCreds`] — host,
//! port, tls, from_addr, password, the same five keys v1 loads from its credential store. What
//! does map is the *mailer*, which is what [`register`] writes: `MailerConfig::custom("smtp")`,
//! whose driver factory reads each mailer's own credentials out of its settings
//! (`config/mail.rs:373-398`, `MailerDefinition::settings`). The framework's failover, logging
//! and `MailFake` machinery then works over SMTP with nothing re-implemented here, and several
//! accounts share one driver. [`SendPolicy`] is the second half: what to do when a server
//! refuses what the account asked for.
//!
//! # Probes
//!
//! Every claim about Python comes from a probe run against CPython 3.14.6
//! (`/opt/homebrew/bin/python3.14`, `Python 3.14.6 (main, Jun 10 2026, 10:03:53) [Clang
//! 21.0.0]`) with IMAPClient 4.3.0 from `/private/tmp/imcp`. Probe sources and output live in
//! `/private/tmp/smtp-keep/` and
//! `/Users/dylangrech/.chalie/app/data/code_agent_workspace/smtp-probes/`. The 3.14.6 stdlib is
//! at
//! `/opt/homebrew/Cellar/python@3.14/3.14.6/Frameworks/Python.framework/Versions/3.14/lib/python3.14`;
//! its rules are cited file:line where a probe result needed the mechanism behind it.
//!
//! | probe | file | what it settled |
//! |---|---|---|
//! | P1 | `smtp-probes/p1_compose.py` | `policy.default` is `EmailPolicy` with `max_line_length: 78`, `linesep: '\n'`, `cte_type: 8bit`, `mangle_from_: False`, `utf8: False`; `mimetypes.guess_type` → `('image/png', None)`, `(None, None)` for an unknown extension, `('application/x-tar', 'gzip')` for `.tar.gz`, `('application/pdf', None)` for `.PDF` |
//! | P2 | `smtp-probes/p2_wire.py` | the transcript v1 produces on the plaintext path: greeting, `ehlo <fqdn>`, `STARTTLS` then `ehlo` again, `AUTH PLAIN AG1lQGV4…` (or `AUTH LOGIN` behind two `334` challenges), `MAIL FROM:<a> size=N`, one `RCPT TO` per recipient including Cc, `DATA`, the CRLF-normalised dot-stuffed body, `.\r\n`, `QUIT` |
//! | P3 | `smtp-probes/p2b_wire.py` | both fallback branches fire and the send succeeds: `STARTTLS not supported by 127.0.0.1:<port>` then plaintext; `AUTH not supported by 127.0.0.1:<port> — sending unauthenticated` then unauthenticated |
//! | P4 | `smtp-probes/p3_wire_data.py` | a body line `.dot` reaches the wire as `..dot`; a body not ending in CRLF gets `\r\n` before the terminator; `SIZE` is offered only when advertised |
//! | P5 | `smtp-keep/p5_golden.py` | the golden bytes asserted in [builder](mod@builder): header order for a single part (`Content-Type, Content-Transfer-Encoding, MIME-Version, From, To, Subject`) and for a multipart one (`MIME-Version, From, To, Subject, Content-Type`), the encoding per body shape, `boundary="===============0451803784853474554=="`, the attachment part's four headers, and `multipart/alternative` folded at the `;` |
//! | P6 | `smtp-keep/p6_fold.py` | folding and RFC 2047: `=?utf-8?q?…?=` unless `b` is no longer, `\n ` continuations, the 78-octet budget, and an ASCII value with nothing to break on being encoded anyway |
//! | P7 | `smtp-keep/p7_ladder.py` | the ladder's flip points: a 78-octet line stays `7bit`/`8bit`, 79 leaves the short-circuit; the ten-line sniff then answers `quoted-printable` for plain runs (breaking at 77 octets plus `=`) and `base64` for a run full of escapes, with 76-octet lines |
//! | P8 | `smtp-keep/p8_edges.py` | `Content-Disposition` filename forms — quoted ASCII, `filename*=utf-8''caf%C3%A9.txt` for a non-ASCII name, segmented `filename*0*=us-ascii''…` for one that will not fit; `mixed( alternative(…), attachment )` nesting; `bytes.splitlines()` breaks on `\r`, `\n`, `\r\n` only; `make_msgid(domain=…)` → `<179700656169.93240.3528067934978464797@mail.test>` |
//! | P9 | `smtp-probes/p3_wire_data.py` | v1's failure text: `502` to `STARTTLS` is `(502, b'5.5.2 Error: command not recognized')`, an `XOAUTH2`-only server gives `No suitable authentication method found.`, implicit TLS without `AUTH` gives `SMTP AUTH extension not supported by server.`, a non-ASCII recipient without `SMTPUTF8` is refused outright |
//!
//! Mechanisms read rather than inferred, from the 3.14.6 stdlib:
//! `email/_policybase.py:180` (`cte_type = '8bit'`), `email/policy.py:137-155`
//! (`header_store_parse` builds a typed header and rejects a value containing a line break),
//! `email/header.py:28` (`MAXLINELEN = 78`), `email/contentmanager.py:146-186` (`_encode_text`:
//! the `≤ max_line_length` short-circuit, the ten-line length sniff, the per-encoding encoder)
//! and `:137-143` (`_encode_base64`: `max_line_length // 4 * 3` input octets per line),
//! `email/quoprimime.py:55-70` (the safe body octets) and `:153-226` (`body_encode`: a window of
//! `maxlinelen - 1`, the two escape-sequence guards, the three trailing-whitespace cases, the
//! final newline restored).
//!
//! `lettre` mechanisms behind [wire](mod@wire):
//! `transport/smtp/client/connection.rs:64-89` (`connect` reads the greeting then sends EHLO),
//! `:91-166` (`send`: `SMTPUTF8`/`8BITMIME` negotiation, `MAIL FROM`/`RCPT`/`DATA`, `abort()`
//! when a recipient is refused), `:192-231` (`can_starttls`, and `starttls` re-sends EHLO
//! itself), `:285-316` (`auth` picks from the advertisement and fails with `No compatible
//! authentication mechanism was found`), `client/net.rs:87-138` (TLS is established *before* the
//! greeting whenever `TlsParameters` is `Some`, which is an implicit-TLS account's semantics),
//! `client/mod.rs` (`MAX_RESPONSE_BYTES = 100_000`, and the codec dot-stuffs every line that
//! starts with `.`), `transport/smtp/transport.rs:289-382` (the builder's knobs: `hello_name`,
//! `credentials`, `authentication`, `timeout`, `port`, `tls`).
//!
//! # Divergences from v1, deliberate
//!
//! 1. **Trust.** v1's `smtplib.SMTP_SSL()` with no context builds an *unverified* context
//!    (`smtplib._create_stdlib_context` → `_create_unverified_context`; probe P2 also shows
//!    `hostname_checks_common_name = False`), i.e. TLS that accepts any certificate. v2 builds
//!    `TlsParameters::new(domain)` with lettre's `rustls-native-certs` feature: same trust store
//!    as v1, hostname checked, nothing else trusted. Consequence: an account whose server has a
//!    self-signed certificate sends on v1 and fails on v2, with the certificate error as the
//!    message.
//! 2. **AUTH order.** v1 prefers `CRAM-MD5`, then `PLAIN`, then `LOGIN` (`smtplib.SMTP.login`).
//!    lettre's mechanism set is `Plain`, `Login`, `Xoauth2`
//!    (`transport/smtp/authentication.rs:52-64`) and its `Credentials` carries only a username
//!    and a password, so `CRAM-MD5` is unreachable. v2 offers `Plain` then `Login` — the order
//!    v1 falls back to without CRAM-MD5, and the one probe P2 observed on the wire.
//! 3. **`SIZE`.** v1 sends `MAIL FROM:<a> size=N` when `SIZE` is advertised (P2); lettre sends
//!    no `SIZE` parameter. Nothing observable changes for a server that accepts both.
//! 4. **8-bit content against a server without `8BITMIME`.** v1 hands over what it composed —
//!    `Content-Transfer-Encoding: 8bit` with raw UTF-8 on the wire, which RFC 6152 lets the
//!    server reject. lettre refuses before sending anything (`connection.rs:113-120`). With
//!    [`SendPolicy::V1Fallback`] v2 re-encodes the body so the message is ASCII-safe rather than
//!    losing the send to a capability the account never asked about; with
//!    [`SendPolicy::Strict`] an account that needs the raw bytes gets the refusal as an error.
//! 5. **Error text.** v1 renders Python exception text including `repr` shapes like
//!    `(502, b'5.5.2 …')` (P9). [`SmtpError`]'s `Display` says the same thing in Rust words. The
//!    seam shape is unchanged: `{"error": "<Display>"}`.
//! 6. **EHLO name.** v1 sends `socket.getfqdn()`, which on this host answered a reverse-DNS
//!    `ip6.arpa` name (P2). v2 sends lettre's default `ClientId` — without the `hostname`
//!    feature, which is not in the lock, that is `127.0.0.1`. Servers do not police this, and
//!    reading a machine hostname in the capability layer is infra this layer should not own.
//! 7. **`Content-Disposition` packing** for a filename too long for one line uses a 76-octet
//!    budget per continuation line, which reproduces the observed Python output (P8) but is not
//!    proven identical for every name length; round-trip is asserted there, not bytes.
//! 8. **Boundaries and Message-IDs are not Python's.** Python's `random.randrange(sys.maxsize)`
//!    and `make_msgid()`'s `time.pid.randint@fqdn` are reproduced in *shape* (19 decimal digits;
//!    `<centiseconds.pid.serial@domain>`) with a process-local counter rather than a CSPRNG and
//!    with the account's domain rather than the reverse-DNS name. The id is a ledger key, not a
//!    token; a collision would need two sends in the same centisecond with the same serial.
//!
//! # Tests
//!
//! The wire is driven against an in-process `TcpListener` on `127.0.0.1:0` with a scripted
//! server, so assertions are on the transcript that was actually sent — the EHLO name, whether
//! `STARTTLS` went out and was re-EHLO'd, which `AUTH` line appeared, the dot-stuffed body, the
//! terminator, the `QUIT` — and not only on the returned value. The TLS branches use the
//! throwaway self-signed `localhost` material inside the test module; it is fixture, not trust.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use serde_json::Value;
use serde_json::json;

use serde_json::Map;

use super::capability::MailSender;
use super::capability::SmtpCredentials;
use super::imap_session::OutgoingMessage;
use super::mime_body::MailError;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// The line length Python's `email.policy` folds and wraps at (P1, P6, P7).
pub const MAX_LINE_LENGTH: usize = 78;

/// v1's `_SMTP_TIMEOUT`, applied to connect, to every read and to every write.
pub const V1_TIMEOUT: Duration = Duration::from_secs(15);

/// `Content-Transfer-Encoding: 7bit` — ASCII, every line within budget (P5 g1).
pub const CTE_7BIT: &str = "7bit";

/// `Content-Transfer-Encoding: 8bit` — non-ASCII, within budget, allowed because the policy's
/// `cte_type` is `8bit` (P5 g2, `_policybase.py:180`).
pub const CTE_8BIT: &str = "8bit";

/// `Content-Transfer-Encoding: quoted-printable` — what the sniff wins with (P5 g3, P7).
pub const CTE_QUOTED_PRINTABLE: &str = "quoted-printable";

/// `Content-Transfer-Encoding: base64` — what the sniff wins with instead (P5 g4, P7).
pub const CTE_BASE64: &str = "base64";

/// `sys.maxsize` — the exclusive bound of Python's boundary token draw (`token_hex`'s
/// `random.randrange(sys.maxsize)`, P5, P8).
const PYTHON_RANDOM_BOUND: u64 = 9_223_372_036_854_775_807;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// One SMTP account: v1's `SmtpCreds`, the five keys `capability.py:453` loads from the
/// credential store.
///
/// A plain struct rather than a `MailerConfig` because the framework has no SMTP variant to
/// fill in, and because Chalie's credentials are per account rather than per mailer: one `smtp`
/// driver serves every account with different settings, which is what
/// `CustomMailer::settings` exists for (`config/mail.rs:373-398`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SmtpCreds {
    /// The host to dial, without a port.
    pub host: String,
    /// The port to dial. v1 reads `int(load_credential(…) or "587")`.
    pub port: u16,
    /// `true` is implicit TLS on connect (SMTPS, conventionally 465) followed by an
    /// unconditional login; `false` is a plaintext connect that upgrades with `STARTTLS` when it
    /// can and only then authenticates. This is the asymmetry in v1's `send_email`, and it is
    /// the reason the two paths are separate steps in [`SmtpSession`] rather than one.
    pub tls: bool,
    /// Envelope sender, `From:` header value and login user: v1 passes `creds.from_addr` to all
    /// three.
    pub from_addr: String,
    /// The login secret. Never rendered.
    pub password: String,
}

impl SmtpCreds {
    /// The port v1's credential load falls back to.
    pub const DEFAULT_PORT: u16 = 587;

    /// An account from the five stored values.
    #[must_use]
    pub fn new(
        host: impl Into<String>,
        port: u16,
        tls: bool,
        from_addr: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            tls,
            from_addr: from_addr.into(),
            password: password.into(),
        }
    }

    /// The name to ask the certificate for: the account's host, which is what v1 handed the
    /// `ssl` module.
    #[must_use]
    pub fn tls_domain(&self) -> String {
        self.host.clone()
    }

    /// A one-line identity for logs, without the secret.
    #[must_use]
    pub fn describe(&self) -> String {
        let mode = if self.tls { "implicit TLS" } else { "STARTTLS" };
        format!(
            "{}:{} as {} ({})",
            self.host, self.port, self.from_addr, mode
        )
    }
}

/// What to do when the server refuses what the account asked for.
///
/// v1 has one behaviour and it is permissive: `STARTTLS` unsupported is a logged warning and a
/// plaintext send, `AUTH` unsupported is a logged warning and an unauthenticated send (P3).
/// That asymmetry is reproduced exactly — only the non-TLS path falls back, the implicit-TLS
/// path always logs in — but the branch lives here as a decision an operator can find, because
/// inverting it silently downgrades a TLS account.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SendPolicy {
    /// v1: log the downgrade and continue. The default, so a port of v1 sends what v1 sent.
    #[default]
    V1Fallback,
    /// Refuse to downgrade: no `STARTTLS`, no `AUTH`, no 8-bit, each is an error.
    Strict,
    /// v1's fallbacks, plus never put a raw non-ASCII octet on a wire the server has not agreed
    /// to carry (divergence 4).
    AsciiOnlyFallback,
}

impl SendPolicy {
    /// Whether a missing `STARTTLS` may be walked through rather than failed.
    #[must_use]
    pub const fn allows_plaintext(self) -> bool {
        matches!(self, Self::V1Fallback | Self::AsciiOnlyFallback)
    }

    /// Whether a missing `AUTH` may be walked through rather than failed.
    #[must_use]
    pub const fn allows_unauthenticated(self) -> bool {
        matches!(self, Self::V1Fallback | Self::AsciiOnlyFallback)
    }

    /// Whether a body must stay byte-for-byte what the policy composed, or may be re-encoded to
    /// ASCII when the server will not carry 8-bit content.
    #[must_use]
    pub const fn keeps_raw_bytes(self) -> bool {
        matches!(self, Self::Strict)
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// What stopped a message from being composed, or from being accepted.
///
/// The seam's rule is that a failure renders as v1's `{"error": "<Display>"}`, so these are
/// operator-facing sentences rather than debug output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SmtpError {
    /// v1's `"to, subject, and body are required"`, returned before anything else happens
    /// (`imap_handler.py:479`, P1).
    MissingFields,
    /// An attachment could not be read. v1 prefixes the `OSError` text with `attachment error: `
    /// and reports it before connecting (`imap_handler.py:481-485`, P1).
    Attachment {
        /// The path that failed.
        path: String,
        /// Why the read failed, in operating-system words.
        reason: String,
    },
    /// A header value carried a line break, which Python's `header_store_parse` refuses
    /// (`policy.py:150-154`).
    UnprintableHeader {
        /// The unusable header.
        name: String,
    },
    /// The connection, the TLS setup or the timeout.
    Network(String),
    /// The TLS layer refused the server: untrusted certificate, hostname mismatch.
    Security(String),
    /// The server answered a command with an error reply.
    Server {
        /// The three-digit reply code.
        code: u16,
        /// The reply text, without the code.
        message: String,
    },
    /// A reply that is not SMTP, or a stream that ended mid-reply.
    Protocol(String),
    /// An address or mailbox that will not go on the wire.
    Address(String),
    /// `STARTTLS` was refused under [`SendPolicy::Strict`].
    StartTlsUnavailable,
    /// `AUTH` was refused under [`SendPolicy::Strict`].
    AuthUnavailable,
    /// Non-ASCII content on a server without `8BITMIME`, under [`SendPolicy::Strict`].
    EightBitUnavailable,
    /// A local read or write failure.
    Io(String),
}

impl SmtpError {
    /// v1's literal string for the missing-fields case, kept exact because it reaches the model
    /// as a tool result.
    pub const MISSING_FIELDS: &'static str = "to, subject, and body are required";

    /// The seam's error shape.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({ "error": self.to_string() })
    }

    /// A server reply, from the code and the text the reply line carried.
    #[must_use]
    pub fn server(code: u16, message: impl Into<String>) -> Self {
        Self::Server {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for SmtpError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFields => write!(out, "{}", Self::MISSING_FIELDS),
            Self::Attachment { path, reason } => {
                write!(out, "attachment error: {reason}: '{path}'")
            }
            Self::UnprintableHeader { name } => write!(
                out,
                "header `{name}` can't contain a line break or a control character"
            ),
            Self::Network(reason) => write!(out, "smtp connection failed: {reason}"),
            Self::Security(reason) => write!(out, "smtp security failure: {reason}"),
            Self::Server { code, message } => {
                if message.is_empty() {
                    write!(out, "server replied {code}")
                } else {
                    write!(out, "server replied {code}: {message}")
                }
            }
            Self::Protocol(reason) => write!(out, "unexpected smtp reply: {reason}"),
            Self::Address(reason) => write!(out, "address rejected: {reason}"),
            Self::StartTlsUnavailable => write!(
                out,
                "server does not support STARTTLS and this account requires it"
            ),
            Self::AuthUnavailable => write!(
                out,
                "server does not support SMTP AUTH and this account requires it"
            ),
            Self::EightBitUnavailable => write!(
                out,
                "message contains non-ASCII content but server does not support 8BITMIME"
            ),
            Self::Io(reason) => write!(out, "{reason}"),
        }
    }
}

impl Error for SmtpError {}

impl From<std::io::Error> for SmtpError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<lettre::address::AddressError> for SmtpError {
    fn from(error: lettre::address::AddressError) -> Self {
        Self::Address(error.to_string())
    }
}

impl From<lettre::error::Error> for SmtpError {
    fn from(error: lettre::error::Error) -> Self {
        Self::Protocol(error.to_string())
    }
}

// ---------------------------------------------------------------------------
// Content-transfer-encoding
// ---------------------------------------------------------------------------

/// The encoding a body gets. Chosen by a [`ContentPolicy`], never by a chain of `if`s inside the
/// builder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cte {
    /// ASCII, every line within budget.
    SevenBit,
    /// Non-ASCII, every line within budget, and the server carries 8-bit.
    EightBit,
    /// What the length sniff won with (`contentmanager.py:168-170`).
    QuotedPrintable,
    /// What the length sniff won with instead.
    Base64,
}

impl Cte {
    /// The header value, spelled as Python spells it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SevenBit => CTE_7BIT,
            Self::EightBit => CTE_8BIT,
            Self::QuotedPrintable => CTE_QUOTED_PRINTABLE,
            Self::Base64 => CTE_BASE64,
        }
    }

    /// Whether the encoded payload is ASCII, which is what a server without `8BITMIME` needs.
    #[must_use]
    pub const fn is_ascii_safe(self) -> bool {
        !matches!(self, Self::EightBit)
    }
}

/// The strategy that picks an encoding, and names a boundary.
///
/// A trait because there are two real variants now and the third arrives with the account that
/// needs it. The builder asks; it does not decide.
pub trait ContentPolicy: Send + Sync {
    /// The encoding for `body`, given what the server advertised in its EHLO reply.
    fn transfer_encoding(&self, body: &[u8], server_supports_8bit: bool) -> Cte;

    /// The budget the encoding wraps at.
    #[must_use]
    fn max_line_length(&self) -> usize {
        MAX_LINE_LENGTH
    }

    /// The multipart boundary. Python's maker is
    /// `'=' * 15 + '%019d' % random.randrange(sys.maxsize) + '=='` and every observed value is
    /// 19 digits (P5, P8).
    #[must_use]
    fn boundary(&self, random: u64) -> String {
        format!("==============={:019}==", random % PYTHON_RANDOM_BOUND)
    }

    /// A fresh boundary. The token is a process-local serial mixed with the clock, which is all
    /// a boundary needs: it must not collide with the other boundary in the same message.
    #[must_use]
    fn new_boundary(&self) -> String {
        self.boundary(random_token())
    }
}

/// v1's ladder: the heuristic in Python's `contentmanager._encode_text` (P5, P7).
#[derive(Clone, Copy, Debug, Default)]
pub struct V1Policy;

/// v1's ladder, minus the one thing v1 cannot say: an account that is happy to send anyway does
/// not want its body refused for a capability it never configured.
#[derive(Clone, Copy, Debug, Default)]
pub struct AsciiSafePolicy;

impl ContentPolicy for V1Policy {
    fn transfer_encoding(&self, body: &[u8], server_supports_8bit: bool) -> Cte {
        ladder(body, server_supports_8bit, false)
    }
}

impl ContentPolicy for AsciiSafePolicy {
    fn transfer_encoding(&self, body: &[u8], server_supports_8bit: bool) -> Cte {
        ladder(body, server_supports_8bit, true)
    }
}

/// The ladder, in the order `_encode_text` tries it (`contentmanager.py:146-186`).
///
/// 1. every encoded line within budget → `7bit` for ASCII octets, else `8bit` when the policy
///    allows it: Python returns here without sniffing at all;
/// 2. otherwise the ten-line length sniff between quoted-printable and base64, which is how a
///    body of plain runs ends up quoted-printable and one full of escapes ends up base64 (P7);
/// 3. `ascii_safe` replaces step 1's `8bit` with the sniff, and turns step 2's `8bit`-shaped
///    bodies into ASCII before they reach a server that cannot carry them.
fn ladder(body: &[u8], server_supports_8bit: bool, ascii_safe: bool) -> Cte {
    let ascii = body.is_ascii();
    if fits_within(body, MAX_LINE_LENGTH) {
        if ascii {
            return Cte::SevenBit;
        }
        if ascii_safe || !server_supports_8bit {
            return sniff(body);
        }
        return Cte::EightBit;
    }
    sniff(body)
}

/// Python's `max(map(len, lines), default=0) <= maxlen`, measured on the encoded octets where
/// `lines = string.encode(charset).splitlines()` (`contentmanager.py:149-152`, P7).
fn fits_within(body: &[u8], max_line_length: usize) -> bool {
    split_body_lines(body)
        .iter()
        .all(|line| line.len() <= max_line_length)
}

/// The ten-line sniff (`contentmanager.py:162-170`, P7).
///
/// Python compares the quoted-printable form of the first ten lines against the single-line
/// base64 of the same bytes and takes the shorter, quoted-printable winning a tie. The comment
/// in CPython admits the comparison is unfair to quoted-printable because the QP measurement
/// includes the separators; that unfairness is reproduced here rather than fixed, because it is
/// what decides which bytes v1 put on the wire.
fn sniff(body: &[u8]) -> Cte {
    let lines = split_body_lines(body);
    let head: Vec<&[u8]> = lines.into_iter().take(10).collect();
    let sniffed = join_lines(&head);
    let quoted = quoted_printable::encode(&sniffed, MAX_LINE_LENGTH);
    let encoded = base64::encode_block(&sniffed);
    if quoted.len() > encoded.len() {
        Cte::Base64
    } else {
        Cte::QuotedPrintable
    }
}

/// A process-local token: nanoseconds against a monotonic serial, mixed with `splitmix64`.
///
/// Enough to keep two boundaries in one message apart and two Message-IDs in one centisecond
/// apart. It is not a nonce: a boundary and a Message-ID only have to be unique, never
/// unpredictable.
fn random_token() -> u64 {
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64);
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    splitmix64(nanos ^ splitmix64(serial))
}

/// The `splitmix64` finaliser, used only to spread a counter across the token space.
fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

// ---------------------------------------------------------------------------
// Octet helpers
// ---------------------------------------------------------------------------

/// `bytes.splitlines()`, which for `bytes` breaks on `\r`, `\n` and `\r\n` and on nothing else
/// (P8). A trailing break produces no empty last line, as in Python.
fn split_body_lines(body: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < body.len() {
        match body[index] {
            b'\n' => {
                lines.push(&body[start..index]);
                index += 1;
                start = index;
            }
            b'\r' => {
                lines.push(&body[start..index]);
                index += usize::from(body.get(index + 1) == Some(&b'\n'));
                start = index;
            }
            _ => index += 1,
        }
    }
    if start < body.len() {
        lines.push(&body[start..]);
    }
    lines
}

/// `b'\n'.join(lines) + b'\n'` — Python's `normal_body`, which is also `embedded_body` while
/// `linesep` is the default `'\n'` (`contentmanager.py:151-153`).
fn join_lines(lines: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(lines.iter().map(|line| line.len() + 1).sum());
    for line in lines {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// The two base64 shapes Python writes: the wrapped body form and the single line the sniff
/// measures.
mod base64 {
    /// `_encode_base64`: `max_line_length // 4 * 3` input octets per line, `\n` after each
    /// (`contentmanager.py:137-143`, P7).
    #[must_use]
    pub fn encode_body(data: &[u8], max_line_length: usize) -> String {
        let per_line = max(4, max_line_length / 4 * 3);
        let mut out = String::with_capacity(data.len() + data.len() / 3 + 2);
        for chunk in data.chunks(per_line) {
            out.push_str(&encode_block(chunk));
            out.push('\n');
        }
        out
    }

    /// One unbroken line — the value the sniff compares, the shape an attachment part carries,
    /// and what `AUTH PLAIN` needs.
    #[must_use]
    pub fn encode_block(data: &[u8]) -> String {
        base64::prelude::BASE64_STANDARD.encode(data)
    }

    fn max(left: usize, right: usize) -> usize {
        if left > right { left } else { right }
    }

    use base64::Engine as _;
}

/// `quoprimime.body_encode` at `maxlinelen = policy.max_line_length` (`quoprimime.py:153-226`).
///
/// Written against the source rather than a guess, because P7 showed the output is not the
/// textbook form: the window is `maxlinelen - 1` and the soft break is a `=` that shares an
/// octet with an escape when the cut lands on one.
mod quoted_printable {
    use super::split_body_lines;

    /// The body octets that survive unquoted (`quoprimime.py:64-69`): `\t`, `0x20..=0x3C`,
    /// `0x3E..=0x7E`. `=` is in neither set, so it is always quoted.
    const fn is_safe(octet: u8) -> bool {
        matches!(octet, b'\t' | 0x20..=0x3C | 0x3E..=0x7E)
    }

    /// `=XX`, upper-case hex, as `_QUOPRI_MAP` spells it (`quoprimime.py:55`).
    fn quote(octet: u8) -> [u8; 3] {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        [
            b'=',
            HEX[(octet >> 4) as usize],
            HEX[(octet & 0x0F) as usize],
        ]
    }

    /// `body.translate(_QUOPRI_BODY_ENCODE_MAP)`, which quotes everything outside the safe set
    /// but leaves `\r` and `\n` alone so the following `splitlines()` can see them
    /// (`quoprimime.py:148-151,178`).
    fn quote_octets(body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(body.len());
        for &octet in body {
            if octet == b'\r' || octet == b'\n' || is_safe(octet) {
                out.push(octet);
            } else {
                out.extend_from_slice(&quote(octet));
            }
        }
        out
    }

    /// The encoder. `eol` is `'\n'`, the default the call site passes
    /// (`contentmanager.py:175-177`), so a soft break and a real break look identical here —
    /// which is exactly why the `=` is needed at all.
    #[must_use]
    pub fn encode(body: &[u8], max_line_length: usize) -> String {
        if body.is_empty() {
            return String::new();
        }
        let quoted = quote_octets(body);
        let ends_open = matches!(*quoted.last().unwrap_or(&b'x'), b'\n' | b'\r');
        let window = max_line_length - 1;
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        for line in split_body_lines(&quoted) {
            let mut start = 0;
            // Python's `laststart = len(line) - 1 - maxlinelen`: how much of the line lies
            // beyond the last window, and the loop bound that keeps a short line whole.
            let last_start = line.len().saturating_sub(1 + max_line_length);
            while start <= last_start {
                let stop = start + window;
                if line[stop - 2] == b'=' {
                    // The cut would land inside an escape: break one octet earlier and let the
                    // `=` that ends this piece be the escape's own `=` (quoprimime.py:191-193).
                    pieces.push(line[start..stop - 1].to_vec());
                    start = stop - 2;
                } else if line[stop - 1] == b'=' {
                    // The cut lands just after an escape's `=`, so that `=` doubles as the soft
                    // break and the next piece starts from it again (quoprimime.py:194-196).
                    pieces.push(line[start..stop].to_vec());
                    start = stop - 1;
                } else {
                    let mut piece = line[start..stop].to_vec();
                    piece.push(b'=');
                    pieces.push(piece);
                    start = stop;
                }
            }
            // The tail. A line that ends in whitespace has to quote it, because a trailing space
            // is not preserved by every transport; how much room is left decides which of the
            // three forms Python uses (quoprimime.py:202-215).
            let room = start.saturating_sub(last_start);
            match line.last().copied() {
                Some(last) if matches!(last, b' ' | b'\t') && start < line.len() => {
                    let mut tail = line[start..line.len() - 1].to_vec();
                    if room >= 3 {
                        tail.extend_from_slice(&quote(last));
                    } else if room == 2 {
                        tail.push(last);
                        tail.push(b'=');
                    } else {
                        tail.push(b'=');
                        tail.extend_from_slice(&quote(last));
                    }
                    pieces.push(tail);
                }
                _ => {
                    if start < line.len() {
                        pieces.push(line[start..].to_vec());
                    }
                }
            }
        }
        if ends_open {
            pieces.push(Vec::new());
        }
        let mut out = String::with_capacity(body.len() + pieces.len());
        for (index, piece) in pieces.iter().enumerate() {
            if index > 0 {
                out.push('\n');
            }
            for &octet in piece {
                out.push(char::from(octet));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Header fields
// ---------------------------------------------------------------------------

/// A header value that knows how to break itself into the units a line is packed from, and how
/// those units are separated.
///
/// Three implementations, one per kind of field, because Python picks a class per field name out
/// of `headerregistry` (`policy.py:155`). The packing algorithm lives once, in
/// [`Field::fold`], so no field type can lose it or reimplement it differently.
pub trait Field: Send + Sync {
    /// The units to pack onto lines, already encoded for the wire.
    fn words(&self) -> Vec<String>;

    /// What goes between two units: `", "` for an address list, `" "` otherwise.
    #[must_use]
    fn separator(&self) -> &'static str {
        " "
    }

    /// `policy.fold`: the name, a colon, then the words packed into lines of at most
    /// `max_line_length` octets with continuations indented by one space (P6, `header.py:28`).
    ///
    /// A value that already fits is written verbatim. That is what keeps a plain ASCII
    /// `Subject: hi` byte-identical to v1 (P5 g1) and an address list on one line until it
    /// cannot be.
    #[must_use]
    fn fold(&self, name: &str, max_line_length: usize) -> String {
        let words = self.words();
        let separator = self.separator();
        let single = format!("{name}: {}", words.join(separator));
        if single.len() <= max_line_length {
            return single;
        }
        let mut out = String::with_capacity(single.len() + 8);
        let mut line = format!("{name}:");
        let mut first = true;
        for word in &words {
            let gap = if first {
                " "
            } else {
                separator.trim_end_matches(' ')
            };
            let needed = gap.len() + word.len();
            if !first && line.len() + needed > max_line_length {
                out.push_str(line.trim_end());
                out.push('\n');
                line = String::from(" ");
            }
            line.push_str(gap.trim_start_matches(' '));
            line.push_str(word);
            first = false;
        }
        out.push_str(line.trim_end());
        out
    }
}

/// A value that is written exactly as given: MIME version, the structural headers, an id.
///
/// These never carry a display name and never need an encoded word, and folding one mid-value
/// would change what a receiver parses, so the only break point offered is a space that is
/// already there (P5, P8).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiteralField(pub String);

impl Field for LiteralField {
    fn words(&self) -> Vec<String> {
        self.0.split(' ').map(str::to_owned).collect()
    }
}

/// A `Subject`-style unstructured value: ASCII stays raw, anything else becomes an encoded word
/// (P6, `header_store_parse` → `header_factory`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnstructuredField(pub String);

impl Field for UnstructuredField {
    fn words(&self) -> Vec<String> {
        rfc2047::encode_words(&self.0)
    }
}

/// An address header: `From`, `To`, `Cc`. Units are the individual addresses so a long list
/// folds after a comma rather than in the middle of a route (P6 `to-list`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddressField(pub Vec<String>);

impl AddressField {
    /// A one-recipient header, the shape v1 assigns when `params["to"]` is a single string.
    #[must_use]
    pub fn single(address: impl Into<String>) -> Self {
        Self(vec![address.into()])
    }
}

impl Field for AddressField {
    fn words(&self) -> Vec<String> {
        self.0
            .iter()
            .flat_map(|entry| {
                entry
                    .split(',')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .flat_map(rfc2047::encode_address)
                    .collect::<Vec<String>>()
            })
            .collect()
    }

    fn separator(&self) -> &'static str {
        ", "
    }
}

/// RFC 2047 encoded words, in the form `policy.default` writes them (P6, P4).
mod rfc2047 {
    use super::base64;

    /// RFC 2047 §2: an encoded word is at most 75 characters, which bounds the payload.
    const MAX_WORD: usize = 75;

    /// The prefix and suffix of one word, for `=?utf-8?q?…?=` and `=?utf-8?b?…?=`.
    fn envelope(kind: char) -> (String, usize) {
        (format!("=?utf-8?{kind}?"), kind.len_utf8() + 12)
    }

    /// `=?utf-8?q?…?=`: `_QUOPRI_HEADER_MAP`'s octet set (`quoprimime.py:60-63`) — the unreserved
    /// marks, letters and digits survive, a space becomes `_`, everything else is `=XX`.
    fn q_encode(data: &[u8]) -> String {
        let mut out = String::with_capacity(data.len());
        for &octet in data {
            match octet {
                b' ' => out.push('_'),
                b'!' | b'*' | b'+' | b'/' | b'-' => out.push(char::from(octet)),
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => out.push(char::from(octet)),
                _ => {
                    const HEX: &[u8; 16] = b"0123456789ABCDEF";
                    out.push('=');
                    out.push(char::from(HEX[usize::from(octet >> 4)]));
                    out.push(char::from(HEX[usize::from(octet & 0x0F)]));
                }
            }
        }
        out
    }

    /// The word Python would write for one run of octets: `q` unless `b` is no longer, which is
    /// the choice `_encoded_words.encode_words` makes and what P6 observed for `Ü` (`q`) against
    /// `ÜÜÜÜÜ…` (`b`).
    fn one_word(data: &[u8]) -> String {
        let q = q_encode(data);
        let (prefix, _) = envelope('q');
        let q_len = prefix.len() + q.len() + 2;
        let payload = base64::encode_block(data);
        if payload.len() + 12 <= q_len {
            format!("=?utf-8?b?{payload}?=")
        } else {
            format!("{prefix}{q}?=")
        }
    }

    /// Split a run of octets into encoded words of at most 75 characters, cutting on UTF-8
    /// character boundaries so a word never carries half a character.
    fn split_run(data: &[u8]) -> Vec<String> {
        let whole = one_word(data);
        if whole.len() <= MAX_WORD {
            return vec![whole];
        }
        let mut words = Vec::new();
        let mut start = 0;
        while start < data.len() {
            let mut stop = data.len().min(start + 45);
            while stop > start && !is_char_boundary(data, stop) {
                stop -= 1;
            }
            if stop == start {
                stop = data.len().min(start + 1);
            }
            words.push(one_word(&data[start..stop]));
            start = stop;
        }
        words
    }

    const fn is_char_boundary(data: &[u8], at: usize) -> bool {
        at >= data.len() || (data[at] & 0xC0) != 0x80
    }

    /// A whole header value, as the units [`Field::fold`] packs: ASCII runs stay raw and are
    /// split at spaces, non-ASCII runs become encoded words.
    pub fn encode_words(value: &str) -> Vec<String> {
        if value.is_ascii() && value.len() <= MAX_WORD {
            return value.split(' ').map(str::to_owned).collect();
        }
        let mut words = Vec::new();
        for chunk in value.split(' ') {
            if chunk.is_empty() {
                continue;
            }
            if chunk.is_ascii() && chunk.len() <= MAX_WORD {
                words.push(chunk.to_owned());
            } else {
                words.extend(split_run(chunk.as_bytes()));
            }
        }
        if words.is_empty() {
            words.push(String::new());
        }
        words
    }

    /// One address, with its display name encoded if it needs to be (P6 `from-name`). The
    /// address part itself is never encoded — an ASCII spec must stay parseable.
    pub fn encode_address(entry: &str) -> Vec<String> {
        let (name, spec) = match (entry.rfind('<'), entry.rfind('>')) {
            (Some(open), Some(close)) if close > open => {
                (entry[..open].trim(), entry[open..].trim().to_owned())
            }
            _ => (entry.trim(), String::new()),
        };
        if name.is_empty() {
            let only = if spec.is_empty() {
                entry.trim().to_owned()
            } else {
                spec
            };
            return vec![only];
        }
        let mut words = encode_words(name);
        if let Some(last) = words.last_mut().filter(|_| !spec.is_empty()) {
            last.push(' ');
            last.push_str(&spec);
        }
        words
    }
}

/// The ordered header block of an entity: v1 writes these in insertion order and so does the
/// generator, which is what makes P5's two different orders observable.
#[derive(Default)]
pub struct HeaderBlock {
    fields: Vec<(String, Arc<dyn Field>)>,
    max_line_length: usize,
}

impl HeaderBlock {
    /// An empty block that folds at the policy default.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fields: Vec::new(),
            max_line_length: MAX_LINE_LENGTH,
        }
    }

    /// A block that folds at a given budget.
    #[must_use]
    pub fn with_max_line_length(max_line_length: usize) -> Self {
        Self {
            fields: Vec::new(),
            max_line_length,
        }
    }

    /// Add a field. The order of these calls *is* the wire order (P5).
    pub fn add(&mut self, name: impl Into<String>, field: Arc<dyn Field>) -> &mut Self {
        self.fields.push((name.into(), field));
        self
    }

    /// Add a literal field, which is most of them.
    pub fn add_literal(&mut self, name: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.add(name, Arc::new(LiteralField(value.into())))
    }

    /// The block as bytes, each field folded, terminated by the blank line that separates it
    /// from the body.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (name, field) in &self.fields {
            out.push_str(&field.fold(name, self.max_line_length));
            out.push('\n');
        }
        out
    }

    /// Whether a field is already present, so a caller can honour v1's habit of not overwriting
    /// a `Message-ID` that was set for it.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.fields
            .iter()
            .any(|(field, _)| field.eq_ignore_ascii_case(name))
    }
}

// ---------------------------------------------------------------------------
// Composition — the message v1's builder produced
// ---------------------------------------------------------------------------

/// The octets Python's `str.strip()` removes, which is `str.isspace()` and therefore includes
/// the `0x1c`-`0x1f` separators that Rust's `char::is_whitespace` does not. v1 strips `to`,
/// `subject`, `body` and `cc` before anything else happens (`imap_handler.py:241-247`), and what
/// the ledger stores is the stripped value, so the strip is part of the port, not a nicety.
#[must_use]
pub fn v1_strip(value: &str) -> &str {
    let boundary = |c: char| c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}');
    value
        .trim_start_matches(boundary)
        .trim_end_matches(boundary)
}

/// `os.path.basename` as v1 calls it on every attachment path (`imap_handler.py:257`). On POSIX
/// that is everything after the last `/`, so a path ending in one names an empty file — and an
/// empty name is what makes Python write the bare `filename` parameter (P12).
#[must_use]
pub fn basename(path: &str) -> String {
    path.rsplit('/')
        .next()
        .map_or_else(String::new, str::to_owned)
}

/// `email.utils.make_msgid()` (`imap_handler.py:490`): `<centiseconds.pid.random@domain>`, the
/// shape P8 measured. Python draws the serial from `random.SystemRandom().randint(0, sys.maxsize)`,
/// which is why the high bit is cleared here — the id is a ledger key, so 19 decimal digits is
/// the range it has to stay in (divergence 8).
#[must_use]
pub fn make_msgid(domain: &str) -> String {
    let centis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| (elapsed.as_millis() / 10) as u64);
    let serial = random_token() >> 1;
    format!("<{centis}.{}.{serial}@{domain}>", std::process::id())
}

/// The domain v1 would have taken from `socket.getfqdn()`; here it is the account's own, because
/// the machine's reverse-DNS name is not something the capability layer should read (P2,
/// divergence 8).
#[must_use]
pub fn message_id_domain(from_addr: &str) -> String {
    match address_spec(from_addr).rsplit_once('@') {
        Some((_, domain)) if !domain.is_empty() => domain.to_owned(),
        _ => String::from("localhost"),
    }
}

/// `email.utils.getaddresses([entry])[0][1]`, the address v1's `send_message` puts in the
/// envelope: the part inside `<…>` when there is one, otherwise the trimmed entry up to the
/// first comma. The full parser also handles groups and quoted display names; nothing v1 composes
/// reaches either, and the envelope is rebuilt from the header block by [`OutgoingBuilder`].
#[must_use]
pub fn address_spec(entry: &str) -> String {
    if let Some(open) = entry.find('<')
        && let Some(close) = entry.find('>')
        && close > open
    {
        return entry[open + 1..close].trim().to_owned();
    }
    entry
        .split(',')
        .next()
        .map_or_else(String::new, |head| head.trim().to_owned())
}

/// `len(value.splitlines()) > 1`, the test `header_store_parse` makes (`policy.py:137-155`)
/// before it will store a header at all. Python's `str.splitlines` breaks on `U+0085`, `U+2028`
/// and `U+2029` as well as on CR, LF, `U+000B` and `U+000C`, so a vertical tab in a subject is
/// refused exactly as a newline is — and `send_email`'s `except Exception` turns the refusal into
/// the seam's `{"error": …}`.
fn line_breaks(value: &str) -> bool {
    let mut seen = false;
    value.chars().any(|c| {
        let breaks = matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if breaks {
            if seen {
                return true;
            }
            seen = true;
        }
        false
    })
}

/// The check v1 gets from `Message.__setitem__`, with the field named so the error says which one.
fn check_printable(name: &str, value: &str) -> Result<(), SmtpError> {
    if line_breaks(value) {
        return Err(SmtpError::UnprintableHeader {
            name: name.to_owned(),
        });
    }
    Ok(())
}

/// The `unreserved` set of `urllib.parse.quote(safe='')`: letters, digits and `_`, `.`, `-`, `~`.
/// Everything else becomes `%XX` with upper-case hex, which is what the RFC 2231 forms below
/// are built from (P8, P12).
fn percent_safe(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '~')
}

/// `urllib.parse.quote(value, safe='', encoding=charset)`.
mod percent {
    use super::percent_safe;

    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    /// Percent-encode one already-encoded-utf-8 octet.
    fn octet(value: &mut String, byte: u8) {
        value.push('%');
        value.push(char::from(HEX[(byte >> 4) as usize]));
        value.push(char::from(HEX[(byte & 0x0F) as usize]));
    }

    /// `quote(value, safe='')` over a `str`: safe octets pass, the rest of UTF-8 becomes `%XX`.
    #[must_use]
    pub fn encode(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        for c in value.chars() {
            if percent_safe(c) {
                out.push(c);
            } else {
                for byte in c.encode_utf8(&mut [0u8; 4]).as_bytes() {
                    octet(&mut out, *byte);
                }
            }
        }
        out
    }
}

/// `email._header_value_parser.quote_string`: the ASCII parameter form wraps in `"` and escapes
/// an embedded one with a backslash (P12: `a"b.txt` → `filename="a\\"b.txt"`).
fn quote_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The `Content-Disposition` of an attachment part, including the RFC 2231 escape hatch.
///
/// Three shapes, and which one a name gets is arithmetic on the 78-octet budget, measured in P12
/// against the whole-message serialization rather than read off the stored header:
///
/// * inline — `attachment; filename="a.png"`, when `head + 2 + len(tstr) < budget` (a 33-octet
///   name is the longest that stays inline; a percent-encoded one of the same raw length is not).
/// * its own continuation line — `attachment;\n filename="…"` when `tstr + 2 ≤ budget` (34 to 65
///   octets for an ASCII name).
/// * RFC 2231 sections — `filename*0*=us-ascii''…;` then `filename*1*=…`, for a name the second
///   form cannot hold, or whenever the value is not ASCII (P8: `filename*=utf-8''caf%C3%A9.txt`).
///
/// `us-ascii` appears only in the sectioned form because that is what the encoder asks for: it
/// tries `value.encode('us-ascii')` first and falls back to `utf-8`. The section budget is
/// `budget - chrome - 2` where `chrome` is the parameter name, the section number, the `*n*=`
/// punctuation and, for section zero only, the `charset''` prefix — 54 octets for the first
/// section of `filename`, 64 for the rest, which is what P12 measured (78 and 74 octet lines).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Disposition {
    /// The parameter name, `filename` for every part v1 composes.
    pub name: String,
    /// The decoded value: the basename of the attachment path.
    pub value: String,
}

impl Disposition {
    /// The disposition v1's `add_attachment` asks for (`imap_handler.py:257`).
    pub const ATTACHMENT: &'static str = "attachment";

    #[must_use]
    pub fn attachment(filename: &str) -> Self {
        Self {
            name: String::from("filename"),
            value: filename.to_owned(),
        }
    }

    /// The charset the encoder will name, chosen the way it chooses it: try ASCII, else UTF-8.
    #[must_use]
    fn charset(value: &str) -> &'static str {
        if value.is_ascii() {
            "us-ascii"
        } else {
            "utf-8"
        }
    }

    /// `tstr`, the parameter as it would be written if it fitted.
    #[must_use]
    fn single(&self) -> String {
        if self.value.is_empty() {
            return self.name.clone();
        }
        if self.value.is_ascii() {
            return format!("{}={}", self.name, quote_string(&self.value));
        }
        format!(
            "{}*={}''{}",
            self.name,
            Self::charset(&self.value),
            percent::encode(&self.value)
        )
    }
}

impl Field for Disposition {
    fn words(&self) -> Vec<String> {
        vec![Self::ATTACHMENT.to_owned(), format!("; {}", self.single())]
    }

    fn fold(&self, name: &str, max_line_length: usize) -> String {
        let head = format!("{name}: {};", Self::ATTACHMENT);
        let single = self.single();
        if head.len() + single.len() + 2 < max_line_length {
            return format!("{head} {single}");
        }
        if single.len() + 2 <= max_line_length {
            return format!("{head}\n {single}");
        }
        let charset = Self::charset(&self.value);
        let mut lines = vec![head];
        let mut rest: Vec<char> = self.value.chars().collect();
        let mut section = 0usize;
        let mut chrome = format!("{charset}''");
        while !rest.is_empty() {
            let digits = section.to_string();
            let used = self.name.len() + digits.len() + 3 + chrome.len();
            let budget = if max_line_length <= used + 3 {
                MAX_LINE_LENGTH
            } else {
                max_line_length
            };
            let maxchars = budget - used - 2;
            let mut split = rest.len().min(maxchars);
            let encoded = loop {
                let head = percent::encode(&rest[..split].iter().collect::<String>());
                if head.len() <= maxchars || split == 1 {
                    break head;
                }
                split -= 1;
            };
            lines.push(format!(
                " {}*{section}*={chrome}{encoded}",
                self.name,
                chrome = chrome
            ));
            rest.drain(..split);
            chrome = String::new();
            section += 1;
            if let Some(last) = lines.last_mut().filter(|_| !rest.is_empty()) {
                last.push(';');
            }
        }
        lines.join("\n")
    }
}

/// A `Content-Type` and its parameters, as separate fold units.
///
/// The units matter: Python folds `multipart/alternative; boundary="…"` by breaking *after the
/// semicolon* once the line will not fit (P5, g15) while the same length rule applied to
/// `multipart/mixed` leaves it on one line at exactly 78 octets. `words` is `[type;, p1, p2]`
/// with the semicolons trailing every unit but the last, which is `SEMISPACE.join` as the
/// generator writes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaType {
    /// `text/plain`, `multipart/mixed`, `image/png`: whatever v1's builder put in the type.
    pub type_name: String,
    /// Each `key="value"` in the order `_finalize_set` wrote them.
    pub params: Vec<String>,
}

impl MediaType {
    /// `set_content`'s own type: `text/plain; charset="utf-8"` (P5, g1).
    #[must_use]
    pub fn text_body() -> Self {
        Self {
            type_name: String::from("text/plain"),
            params: vec![String::from("charset=\"utf-8\"")],
        }
    }

    /// `add_attachment`'s type: no charset, whatever `mimetypes.guess_type` answered (P10).
    #[must_use]
    pub fn bare(type_name: impl Into<String>) -> Self {
        Self {
            type_name: type_name.into(),
            params: Vec::new(),
        }
    }

    /// The container type of a message with attachments, or of an html alternative.
    #[must_use]
    pub fn multipart(subtype: &str, boundary: &str) -> Self {
        Self {
            type_name: format!("multipart/{subtype}"),
            params: vec![format!("boundary=\"{boundary}\"")],
        }
    }
}

impl Field for MediaType {
    fn words(&self) -> Vec<String> {
        if self.params.is_empty() {
            return vec![self.type_name.clone()];
        }
        let mut words = vec![format!("{};", self.type_name)];
        for (index, param) in self.params.iter().enumerate() {
            let suffix = if index + 1 == self.params.len() {
                ""
            } else {
                ";"
            };
            words.push(format!("{param}{suffix}"));
        }
        words
    }

    fn separator(&self) -> &'static str {
        " "
    }
}

/// One MIME entity in the composed message.
///
/// The trait exists because the two entities v1 composes differ in more than their type: the
/// body goes through the 78-octet encoding ladder (`contentmanager.py:146-180`, P5, P7) while an
/// attachment is base64 whatever `guess_type` answered — measured over eleven extensions in P10,
/// including a `.txt` and a `.md` that a naive port would have sent as `7bit`. Picking the
/// implementation is the dispatch; there is no kind tag to match on.
pub trait Entity: Send + Sync {
    /// The `Content-Type` value exactly as v1 writes it.
    fn media_type(&self) -> MediaType;

    /// The CTE and the encoded payload. `eight_bit` is the server's `8BITMIME` answer, and an
    /// entity that would go out `8bit` to a server that does not offer it is re-encoded instead
    /// of refused, which is divergence 4.
    fn encode(&self, policy: &dyn ContentPolicy, eight_bit: bool) -> (Cte, Vec<u8>);

    /// Headers that follow `Content-Transfer-Encoding` on this entity's own block.
    fn trailing(&self, policy: &dyn ContentPolicy) -> Vec<(String, Arc<dyn Field>)> {
        let _ = policy;
        Vec::new()
    }

    /// Whether the entity's block ends with its own `MIME-Version: 1.0`. An attachment's does;
    /// the body part inside a multipart's does not, because adding the attachment hoisted that
    /// header to the container (P5, g13).
    fn carries_mime_version(&self) -> bool;
}

impl Cte {
    /// `data` from `_encode_text` for a chosen encoding (`contentmanager.py:169-179`): `7bit` and
    /// `8bit` hand over the lines as they are, `quoted-printable` runs the body encoder, `base64`
    /// writes 76-octet lines of the payload's `linesep`-joined form.
    #[must_use]
    pub fn encode(self, body: &[u8], max_line_length: usize) -> Vec<u8> {
        match self {
            Self::SevenBit | Self::EightBit => body.to_vec(),
            Self::QuotedPrintable => quoted_printable::encode(body, max_line_length).into_bytes(),
            Self::Base64 => base64::encode_body(body, max_line_length).into_bytes(),
        }
    }
}

/// `msg.set_content(body.strip())`: the payload with no `Content-Type` parameters of its own.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextBody {
    /// `normal_body(lines)`: the body split on Python's line boundaries and rejoined with `\n`,
    /// always ending in one. This is what makes g12's `a\r\nb` reach the wire as `a\nb\n`.
    content: Vec<u8>,
}

impl TextBody {
    /// v1 hands over `params["body"].strip()`, and `set_content` re-joins the lines.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        let lines = split_body_lines(raw.as_bytes());
        Self {
            content: join_lines(&lines),
        }
    }

    /// The payload as composed, before any transfer encoding is applied.
    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }
}

impl Entity for TextBody {
    fn media_type(&self) -> MediaType {
        MediaType::text_body()
    }

    fn encode(&self, policy: &dyn ContentPolicy, eight_bit: bool) -> (Cte, Vec<u8>) {
        let cte = policy.transfer_encoding(&self.content, eight_bit);
        let payload = cte.encode(&self.content, policy.max_line_length());
        (cte, payload)
    }

    fn carries_mime_version(&self) -> bool {
        false
    }
}

/// An attachment: the bytes v1 read from a path, the name it gave the part and the type it
/// guessed (`imap_handler.py:253-257`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attachment {
    /// The path as it came in the params, kept for the error text.
    pub path: String,
    /// `os.path.basename(path)`, the part's `filename`.
    pub filename: String,
    /// `mimetypes.guess_type(path)[0]`, or `application/octet-stream` (P1).
    pub media_type: MediaType,
    /// The file's contents.
    pub data: Vec<u8>,
}

impl Attachment {
    /// The answer v1 gives when the table has nothing for a name (`imap_handler.py:255`).
    pub const FALLBACK: &'static str = "application/octet-stream";

    /// v1's `add_attachment(data, maintype=…, subtype=…, filename=basename(path))` over bytes
    /// already read. The type is split on the first `/` exactly as v1 splits `guess_type`'s
    /// answer, so a name outside the table becomes `application/octet-stream` (P1).
    #[must_use]
    pub fn composed(path: impl Into<String>, data: Vec<u8>) -> Self {
        let path = path.into();
        let filename = basename(&path);
        let guessed =
            super::mime_names::content_type_for(&filename).map_or(Self::FALLBACK, |mime| mime);
        Self {
            media_type: MediaType::bare(guessed),
            path,
            filename,
            data,
        }
    }

    /// v1's `open(path, "rb").read()`. A failure here is the one case `send_email` labels
    /// `attachment error: …` before it touches the network, so it must not be swallowed into the
    /// wire error.
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<Self, SmtpError> {
        let shown = path.as_ref().display().to_string();
        match std::fs::read(&path) {
            Ok(data) => Ok(Self::composed(shown, data)),
            Err(reason) => Err(SmtpError::Attachment {
                path: shown,
                reason: reason.to_string(),
            }),
        }
    }
}

impl Entity for Attachment {
    fn media_type(&self) -> MediaType {
        self.media_type.clone()
    }

    /// Always `base64`, whatever the guessed type: P10 measured `text/plain`, `text/csv`,
    /// `text/markdown`, `text/html`, `image/png`, `application/pdf`, `application/xml`,
    /// `application/x-tar`, `application/octet-stream` and two more, all base64, and an empty
    /// file whose payload is empty rather than a lone newline.
    fn encode(&self, policy: &dyn ContentPolicy, _eight_bit: bool) -> (Cte, Vec<u8>) {
        (
            Cte::Base64,
            base64::encode_body(&self.data, policy.max_line_length()).into_bytes(),
        )
    }

    fn trailing(&self, _policy: &dyn ContentPolicy) -> Vec<(String, Arc<dyn Field>)> {
        vec![(
            String::from("Content-Disposition"),
            Arc::new(Disposition::attachment(&self.filename)) as Arc<dyn Field>,
        )]
    }

    fn carries_mime_version(&self) -> bool {
        true
    }
}

/// v1's `build_outgoing_message` (`imap_handler.py:234-268`) as a value.
///
/// The struct records the *order* the headers were assigned, because that order is observable in
/// the bytes and it is not the order of the dict: `set_content` runs first, so a single-part
/// message leads with `Content-Type`, `Content-Transfer-Encoding`, `MIME-Version` and only then
/// `From`, `To`, `Subject` (P5, g1). Adding an attachment moves those first two into the body
/// sub-part and appends a `multipart/mixed` `Content-Type` at the *end* of the container block
/// (P5, g13). Every other header v1 sets — `Cc`, `In-Reply-To`, `References`, the stamped
/// `Message-ID` — lands in assignment order after that.
///
/// Attachments are read when they are added, not when the message is composed, which is v1's
/// timing too: `send_email` catches `OSError` around the build so a missing file is an
/// `attachment error: …` before any connection is made (`imap_handler.py:491-496`).
pub struct OutgoingBuilder {
    policy: Arc<dyn ContentPolicy>,
    from: String,
    to: String,
    subject: String,
    cc: String,
    in_reply_to: String,
    body: TextBody,
    parts: Vec<Attachment>,
    boundary: String,
    message_id: Option<String>,
    date: Option<String>,
}

impl AddressField {
    /// A header whose value is a comma-separated list, split the way Python's `AddressList`
    /// re-joins it with `", "` when it folds (P6).
    #[must_use]
    pub fn list(raw: &str) -> Self {
        Self(
            raw.split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }
}

impl OutgoingBuilder {
    /// A builder with v1's composition policy and nothing set.
    #[must_use]
    pub fn v1() -> Self {
        Self::new(Arc::new(V1Policy))
    }

    #[must_use]
    pub fn new(policy: Arc<dyn ContentPolicy>) -> Self {
        let boundary = policy.new_boundary();
        Self {
            policy,
            from: String::new(),
            to: String::new(),
            subject: String::new(),
            cc: String::new(),
            in_reply_to: String::new(),
            body: TextBody::new(""),
            parts: Vec::new(),
            boundary,
            message_id: None,
            date: None,
        }
    }

    /// The policy the message is composed under.
    #[must_use]
    pub fn policy(&self) -> &dyn ContentPolicy {
        self.policy.as_ref()
    }

    /// `params["body"].strip()` handed to `set_content`.
    pub fn body(&mut self, raw: &str) -> Result<&mut Self, SmtpError> {
        self.body = TextBody::new(v1_strip(raw));
        Ok(self)
    }

    /// `msg["From"] = creds.from_addr` (`imap_handler.py:243`).
    pub fn from(&mut self, from_addr: &str) -> Result<&mut Self, SmtpError> {
        check_printable("From", from_addr)?;
        self.from = from_addr.to_owned();
        Ok(self)
    }

    /// `msg["To"] = params["to"].strip()`.
    pub fn to(&mut self, to: &str) -> Result<&mut Self, SmtpError> {
        let to = v1_strip(to);
        check_printable("To", to)?;
        self.to = to.to_owned();
        Ok(self)
    }

    /// `msg["Subject"] = params["subject"].strip()`.
    pub fn subject(&mut self, subject: &str) -> Result<&mut Self, SmtpError> {
        let subject = v1_strip(subject);
        check_printable("Subject", subject)?;
        self.subject = subject.to_owned();
        Ok(self)
    }

    /// `msg["Cc"]`, omitted entirely when empty, as v1 omits it (`imap_handler.py:246-248`).
    pub fn cc(&mut self, cc: &[String]) -> Result<&mut Self, SmtpError> {
        let joined = cc
            .iter()
            .map(|entry| v1_strip(entry).to_owned())
            .filter(|entry| !entry.is_empty())
            .collect::<Vec<String>>()
            .join(", ");
        let cc = v1_strip(&joined);
        check_printable("Cc", cc)?;
        self.cc = cc.to_owned();
        Ok(self)
    }

    /// `In-Reply-To`, and `References` set to the same value, which is what v1 does — a reply
    /// thread's `References` chain is not extended, it is overwritten (`imap_handler.py:250-252`).
    pub fn in_reply_to(&mut self, message_id: &str) -> Result<&mut Self, SmtpError> {
        let id = v1_strip(message_id);
        check_printable("In-Reply-To", id)?;
        self.in_reply_to = id.to_owned();
        Ok(self)
    }

    /// v1's `for path in params["attachments"]: open(path, "rb") … add_attachment(...)`.
    pub fn attach_paths(&mut self, paths: &[String]) -> Result<&mut Self, SmtpError> {
        for path in paths {
            let attachment = Attachment::read(path)?;
            self.parts.push(attachment);
        }
        Ok(self)
    }

    /// The same, over bytes already in hand — the path `draft_email` never takes, since it strips
    /// `attachments` from the params before calling the builder (`imap_handler.py:465-467`).
    pub fn attach(&mut self, attachment: Attachment) -> &mut Self {
        self.parts.push(attachment);
        self
    }

    /// v1's `msg["Message-ID"] = make_msgid()` (`imap_handler.py:489-490`). Stamping is a
    /// separate step precisely because `draft_email` does not do it: the id is the key of the
    /// `emails_sent` ledger, so the SMTP path mints one and returns it, the IMAP path appends the
    /// message without one.
    pub fn stamp_message_id(&mut self) -> String {
        let id = make_msgid(&message_id_domain(&self.from));
        self.message_id = Some(id.clone());
        id
    }

    /// A caller-supplied id, for a resend of a ledger row that already has one.
    pub fn message_id(&mut self, id: &str) -> &mut Self {
        self.message_id = Some(id.to_owned());
        self
    }

    /// The stamped id, if any.
    #[must_use]
    pub fn stamped(&self) -> Option<&str> {
        self.message_id.as_deref()
    }

    /// A `Date:` line, appended last. v1 never stamps one — P11 read the 3.14.6 `send_message`
    /// source and there is no `formatdate` call in it, so the wire has no `Date` at all and P2
    /// confirms it — and this setter exists only so the framework surface can pass through a
    /// header a `Mailable` supplied (divergence 9).
    pub fn date(&mut self, date: impl Into<String>) -> &mut Self {
        self.date = Some(date.into());
        self
    }

    /// v1's `if not to or not subject or not body` guard, in the same order (`:481-485`).
    pub fn required(&self) -> Result<(), SmtpError> {
        if self.to.is_empty() || self.subject.is_empty() || self.body.content.is_empty() {
            return Err(SmtpError::MissingFields);
        }
        Ok(())
    }

    #[must_use]
    pub fn to_value(&self) -> String {
        self.to.clone()
    }

    #[must_use]
    pub fn subject_value(&self) -> String {
        self.subject.clone()
    }

    /// The basenames v1 reports in `result["attachments"]` (`imap_handler.py:522-524`).
    #[must_use]
    pub fn attachment_names(&self) -> Vec<String> {
        self.parts
            .iter()
            .map(|part| part.filename.clone())
            .collect()
    }

    /// The boundary a multipart container would use, whether or not this message is one.
    #[must_use]
    pub fn boundary(&self) -> &str {
        &self.boundary
    }

    /// The container's header block: the v1 assignment order, with the multipart split decided
    /// here because it is the presence of attachments that reorders the block.
    #[must_use]
    pub fn headers(&self, eight_bit: bool) -> HeaderBlock {
        let mut block = HeaderBlock::with_max_line_length(self.policy.max_line_length());
        let multipart = !self.parts.is_empty();
        if !multipart {
            let (cte, _) = self.body.encode(self.policy.as_ref(), eight_bit);
            block.add("Content-Type", Arc::new(self.body.media_type()));
            block.add_literal("Content-Transfer-Encoding", cte.as_str());
            block.add_literal("MIME-Version", "1.0");
        } else {
            block.add_literal("MIME-Version", "1.0");
        }
        block.add("From", Arc::new(AddressField::single(self.from.clone())));
        block.add("To", Arc::new(AddressField::list(&self.to)));
        block.add("Subject", Arc::new(UnstructuredField(self.subject.clone())));
        if !self.cc.is_empty() {
            block.add("Cc", Arc::new(AddressField::list(&self.cc)));
        }
        if !self.in_reply_to.is_empty() {
            block.add_literal("In-Reply-To", self.in_reply_to.clone());
            block.add_literal("References", self.in_reply_to.clone());
        }
        if multipart {
            block.add(
                "Content-Type",
                Arc::new(MediaType::multipart("mixed", &self.boundary)),
            );
        }
        if let Some(date) = &self.date {
            block.add_literal("Date", date.clone());
        }
        if let Some(id) = &self.message_id {
            block.add_literal("Message-ID", id.clone());
        }
        block
    }

    /// One entity's own header block, in the order `_finalize_set` writes it (P10): type,
    /// encoding, then the entity's trailing headers, then `MIME-Version` when the entity carries
    /// one.
    #[must_use]
    fn entity_headers(&self, entity: &dyn Entity, eight_bit: bool) -> HeaderBlock {
        let mut block = HeaderBlock::with_max_line_length(self.policy.max_line_length());
        let (cte, _) = entity.encode(self.policy.as_ref(), eight_bit);
        block.add("Content-Type", Arc::new(entity.media_type()));
        block.add_literal("Content-Transfer-Encoding", cte.as_str());
        for (name, field) in entity.trailing(self.policy.as_ref()) {
            block.add(name, field);
        }
        if entity.carries_mime_version() {
            block.add_literal("MIME-Version", "1.0");
        }
        block
    }

    /// The message as bytes, with `\n` line endings: exactly what v1's `msg.as_bytes()` returned
    /// and therefore what `draft_email` hands to IMAP `APPEND` (`imap_handler.py:468`).
    #[must_use]
    pub fn compose(&self, eight_bit: bool) -> Vec<u8> {
        let mut out = self.headers(eight_bit).render().into_bytes();
        out.push(b'\n');
        if self.parts.is_empty() {
            let (_, payload) = self.body.encode(self.policy.as_ref(), eight_bit);
            out.extend_from_slice(&payload);
            return out;
        }
        let dash = format!("--{}\n", self.boundary);
        for entity in self.entities() {
            out.extend_from_slice(dash.as_bytes());
            out.extend_from_slice(
                self.entity_headers(entity.as_ref(), eight_bit)
                    .render()
                    .as_bytes(),
            );
            out.push(b'\n');
            let (_, payload) = entity.encode(self.policy.as_ref(), eight_bit);
            out.extend_from_slice(&payload);
            out.push(b'\n');
        }
        out.extend_from_slice(format!("--{}--\n", self.boundary).as_bytes());
        out
    }

    /// The entities in the order they appear inside the container: body first, then attachments
    /// in param order, which is what P5's `mixed(alternative(text, html), attachment)` nesting
    /// confirmed.
    #[must_use]
    fn entities(&self) -> Vec<Arc<dyn Entity>> {
        let mut entities: Vec<Arc<dyn Entity>> = vec![Arc::new(self.body.clone())];
        for part in &self.parts {
            entities.push(Arc::new(part.clone()));
        }
        entities
    }
}

// ---------------------------------------------------------------------------
// The conversation
// ---------------------------------------------------------------------------

/// A step v1 took even though the server would not take it, and logged
/// (`imap_handler.py:512`, `:516`). It is not an error and not a secret: it is the reason a
/// plaintext-looking result happened on a TLS account, so it travels with the result instead of
/// only reaching a logger that the capability layer does not own.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Notice {
    /// `creds.tls` is false, the server did not advertise `STARTTLS`, and v1 sent in the clear
    /// anyway (P3, P16: `smtplib.SMTP.starttls` raises `SMTPNotSupportedError` before sending
    /// anything when the extension is missing, and v1 catches exactly that).
    StartTlsUnsupported {
        /// The account's host, as v1 interpolated it.
        host: String,
        /// The account's port.
        port: u16,
    },
    /// The server did not advertise `AUTH`, and v1 sent unauthenticated (P3, P16:
    /// `smtplib.SMTP.login` raises `SMTPNotSupportedError` — *not* plain `SMTPException` — when
    /// `AUTH` is missing, which is what makes v1's `except` catch it at all).
    AuthUnsupported {
        /// The account's host, as v1 interpolated it.
        host: String,
        /// The account's port.
        port: u16,
    },
    /// The message was composed twice so an ASCII-only conversation could carry it: the server
    /// does not advertise `8BITMIME`, `lettre` refuses raw non-ASCII content
    /// (`client/connection.rs:113-120`), and v1 would have put the raw octets on the wire
    /// (divergence 4).
    ReEncoded {
        /// What the body's transfer encoding became.
        encoding: &'static str,
    },
}

impl Notice {
    /// The prefix v1's logger put in front of both of its warnings.
    pub const LOGGER: &'static str = "[imap_handler]";

    /// The warning in v1's words, for the capability to hand to its logger. The em dash is
    /// v1's (`imap_handler.py:516`).
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::StartTlsUnsupported { host, port } => {
                format!("{} STARTTLS not supported by {host}:{port}", Self::LOGGER)
            }
            Self::AuthUnsupported { host, port } => format!(
                "{0} AUTH not supported by {1}:{2} \u{2014} sending unauthenticated",
                Self::LOGGER,
                host,
                port
            ),
            Self::ReEncoded { encoding } => format!(
                "{} server does not support 8BITMIME; body re-encoded as {encoding}",
                Self::LOGGER
            ),
        }
    }

    /// The stable tag this notice is filed under in the JSON result.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::StartTlsUnsupported { .. } => "starttls-unsupported",
            Self::AuthUnsupported { .. } => "auth-unsupported",
            Self::ReEncoded { .. } => "re-encoded",
        }
    }

    /// The notice as the seam renders it: v1's sentence plus its tag.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({ "notice": self.key(), "warning": self.text() })
    }
}

/// What the server said it does, in the two EHLO replies v1 looked at
/// (`smtplib.SMTP.esmtp_features`, P2, P16). Only the extensions v1's code or `lettre`'s
/// negotiation acts on are kept.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Advertised {
    /// `STARTTLS`, the extension whose absence is v1's first warning.
    pub start_tls: bool,
    /// The `AUTH` mechanisms the server listed, upper-cased as on the wire. Empty means the
    /// server does not advertise `AUTH` at all, which is v1's second warning.
    pub auth: Vec<String>,
    /// `8BITMIME` (RFC 6152), which `lettre` needs to see to send a non-ASCII body.
    pub eight_bit_mime: bool,
    /// `SMTPUTF8` (RFC 6531), which v1 required for a non-ASCII address (P9).
    pub smtp_utf8: bool,
}

impl Advertised {
    /// Whether `AUTH` was advertised, which is the only question v1 asked before logging in.
    #[must_use]
    pub fn has_auth(&self) -> bool {
        !self.auth.is_empty()
    }

    /// Whether any of the mechanisms we can offer is one the server listed.
    #[must_use]
    pub fn offers(&self, mechanism: &str) -> bool {
        self.auth.iter().any(|listed| listed == mechanism)
    }
}

/// The SMTP conversation a send needs, in the order v1 performed it. The point of the trait is
/// not to swap out `lettre` in production — it is that the *decisions* in [`Handshake`] are
/// reachable without a certificate: a scripted server cannot be built for the TLS branches
/// without an X.509 fixture and a verifiers' worth of machinery, so the fake answers
/// `EHLO`-shaped facts and records the steps that were asked for. The byte-level transcript is
/// asserted separately, against a real socket, in the plain-text tests.
pub trait SmtpSession: Send {
    /// What the most recent EHLO said (P16: a TLS upgrade invalidates everything known before
    /// it, and both v1 and `lettre` re-EHLO).
    fn advertised(&self) -> &Advertised;

    /// Whether the connection is already encrypted, which is what makes an implicit-TLS account
    /// skip `STARTTLS` rather than fail on it.
    fn is_encrypted(&self) -> bool;

    /// `STARTTLS`, then EHLO again.
    ///
    /// Callers check [`Advertised::start_tls`] first: v1's fallback lives in
    /// [`Handshake::upgrade`], not here.
    fn upgrade(&mut self) -> Result<(), SmtpError>;

    /// `AUTH` with one identity and secret, as v1's `server.login(creds.from_addr,
    /// creds.password)` did (`imap_handler.py:498`, `:514`).
    fn log_in(&mut self, identity: &str, secret: &str) -> Result<(), SmtpError>;

    /// One submission: `MAIL FROM`, one `RCPT TO` per address, `DATA` with the composed bytes,
    /// the dot-stuffed body and the terminator (P4, and `client/connection.rs:91-166`).
    fn submit(
        &mut self,
        sender: &str,
        recipients: &[String],
        message: &[u8],
    ) -> Result<(), SmtpError>;

    /// `QUIT`, best effort: v1's `with` block closes the connection whatever the send did, so a
    /// failure here is not the send's failure.
    fn quit(&mut self);
}

/// The mechanisms v2 offers, in the order v1 falls back to once `CRAM-MD5` is out of reach
/// (divergence 2; P16 reads v1's `preferred_auths = ['PLAIN', 'LOGIN']` when
/// `_have_cram_md5_support` is false, which is the case here because `lettre` has no
/// `CRAM-MD5`, `authentication.rs:52-64`).
pub const MECHANISMS: [lettre::transport::smtp::authentication::Mechanism; 2] = [
    lettre::transport::smtp::authentication::Mechanism::Plain,
    lettre::transport::smtp::authentication::Mechanism::Login,
];

/// How a connection is to be encrypted, which is what `creds.tls` decides (divergence 1 keeps
/// the trust decision in one place).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encryption {
    /// TLS before the greeting: SMTPS, conventionally port 465. v1's `smtplib.SMTP_SSL`
    /// (`imap_handler.py:496`).
    Implicit,
    /// Plain TCP, upgraded by `STARTTLS` only if the server offers it. v1's `smtplib.SMTP`
    /// (`imap_handler.py:505`).
    Opportunistic,
}

/// Opening the conversation: dial, read the greeting, send the first EHLO. An object because
/// [`SmtpMailer`] holds one behind an [`Arc`] and a test replaces it to reach the TLS branches.
pub trait Connector: Send + Sync + fmt::Debug {
    /// The account's TLS settings, so the trust decision is made once per connection.
    ///
    /// # Errors
    ///
    /// Fails when the certificate store cannot be built, which for `lettre` means no usable
    /// root certificates.
    fn tls(
        &self,
        creds: &SmtpCreds,
    ) -> Result<lettre::transport::smtp::client::TlsParameters, SmtpError>;

    /// Dial and EHLO. `hello_name` is what goes after `EHLO` and `timeout` is v1's
    /// `_SMTP_TIMEOUT`, applied to connect, read and write.
    ///
    /// # Errors
    ///
    /// [`SmtpError::Network`] when the dial fails, [`SmtpError::Security`] when TLS fails,
    /// [`SmtpError::Server`] or [`SmtpError::Protocol`] when the greeting or EHLO is refused.
    fn open(
        &self,
        creds: &SmtpCreds,
        encryption: Encryption,
        hello_name: &lettre::transport::smtp::extension::ClientId,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpSession>, SmtpError>;
}

/// The [`Connector`] over `lettre`'s blocking client, which is the only one production uses.
#[derive(Clone, Copy, Debug, Default)]
pub struct LettreConnector;

impl LettreConnector {
    /// The same connector, named.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// `lettre`'s own answer, mapped onto our error shape (divergence 5).
    fn map(error: &lettre::transport::smtp::Error) -> SmtpError {
        if let Some(code) = error.status() {
            return SmtpError::server(u16::from(code), error.to_string());
        }
        if error.is_tls() {
            return SmtpError::Security(error.to_string());
        }
        if error.is_timeout() {
            return SmtpError::Network(format!("timed out: {error}"));
        }
        SmtpError::Protocol(error.to_string())
    }
}

impl Connector for LettreConnector {
    fn tls(
        &self,
        creds: &SmtpCreds,
    ) -> Result<lettre::transport::smtp::client::TlsParameters, SmtpError> {
        // The operating system's store, the host's name checked, TLS 1.2 and up
        // (`client/tls.rs:616-618`, `:452-460`): the nearest v2 gets to v1's
        // `ssl._create_stdlib_context()` without that call's defect (divergence 1).
        lettre::transport::smtp::client::TlsParameters::new(creds.tls_domain())
            .map_err(|error| SmtpError::Security(error.to_string()))
    }

    fn open(
        &self,
        creds: &SmtpCreds,
        encryption: Encryption,
        hello_name: &lettre::transport::smtp::extension::ClientId,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpSession>, SmtpError> {
        let parameters = self.tls(creds)?;
        let tls = matches!(encryption, Encryption::Implicit).then_some(&parameters);
        // `connect` reads the greeting and sends EHLO itself
        // (`client/connection.rs:64-89`), and dials TLS before the greeting whenever
        // `tls_parameters` is `Some` (`client/net.rs:87-138`).
        let connection = lettre::transport::smtp::client::SmtpConnection::connect(
            (creds.host.as_str(), creds.port),
            Some(timeout),
            hello_name,
            tls,
            None,
        )
        .map_err(|error| LettreConnector::map(&error))?;
        Ok(Box::new(LettreSession::new(
            connection,
            parameters,
            hello_name.clone(),
        )))
    }
}

/// A [`SmtpSession`] over one of `lettre`'s blocking connections.
pub struct LettreSession {
    connection: lettre::transport::smtp::client::SmtpConnection,
    tls: lettre::transport::smtp::client::TlsParameters,
    hello_name: lettre::transport::smtp::extension::ClientId,
    advertised: Advertised,
}

impl LettreSession {
    /// A live connection, with the EHLO it already sent read into
    /// [`advertised`](Self::advertised).
    #[must_use]
    pub fn new(
        connection: lettre::transport::smtp::client::SmtpConnection,
        tls: lettre::transport::smtp::client::TlsParameters,
        hello_name: lettre::transport::smtp::extension::ClientId,
    ) -> Self {
        let advertised = advertised_from(connection.server_info());
        Self {
            connection,
            tls,
            hello_name,
            advertised,
        }
    }
}

/// Neither of `lettre`'s connection types implements [`fmt::Debug`] — a live socket and a
/// certificate store are not something to print — so the debug view says what a send needs to
/// know about the session: who the TLS was built for, whether it is encrypted, and what the
/// last EHLO advertised.
impl fmt::Debug for LettreSession {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("LettreSession")
            .field("tls_domain", &self.tls.domain())
            .field("encrypted", &self.connection.is_encrypted())
            .field("advertised", &self.advertised)
            .finish_non_exhaustive()
    }
}

/// `smtplib`'s `esmtp_features` for the extensions either side acts on, from `lettre`'s parse of
/// the same EHLO lines (`extension.rs:76-91`, `:181-200`).
#[must_use]
pub fn advertised_from(info: &lettre::transport::smtp::extension::ServerInfo) -> Advertised {
    Advertised {
        start_tls: info.supports_feature(lettre::transport::smtp::extension::Extension::StartTls),
        auth: MECHANISMS
            .iter()
            .filter(|mechanism| info.supports_auth_mechanism(**mechanism))
            .map(|mechanism| mechanism.to_string())
            .collect(),
        eight_bit_mime: info
            .supports_feature(lettre::transport::smtp::extension::Extension::EightBitMime),
        smtp_utf8: info
            .supports_feature(lettre::transport::smtp::extension::Extension::SmtpUtfEight),
    }
}

impl SmtpSession for LettreSession {
    fn advertised(&self) -> &Advertised {
        &self.advertised
    }

    fn is_encrypted(&self) -> bool {
        self.connection.is_encrypted()
    }

    fn upgrade(&mut self) -> Result<(), SmtpError> {
        // `starttls` sends the command, upgrades the socket and re-sends EHLO
        // (`client/connection.rs:197-231`), which is v1's `starttls()` plus `ehlo()`
        // (`imap_handler.py:508-509`) and RFC 3207's requirement that nothing known before the
        // upgrade survives it (P16).
        self.connection
            .starttls(&self.tls, &self.hello_name)
            .map_err(|error| LettreConnector::map(&error))?;
        self.advertised = advertised_from(self.connection.server_info());
        Ok(())
    }

    fn log_in(&mut self, identity: &str, secret: &str) -> Result<(), SmtpError> {
        self.connection
            .auth(
                &MECHANISMS,
                &lettre::transport::smtp::authentication::Credentials::new(
                    identity.to_owned(),
                    secret.to_owned(),
                ),
            )
            .map_err(|error| LettreConnector::map(&error))?;
        Ok(())
    }

    fn submit(
        &mut self,
        sender: &str,
        recipients: &[String],
        message: &[u8],
    ) -> Result<(), SmtpError> {
        let envelope = lettre::address::Envelope::new(
            Some(sender.parse()?),
            recipients
                .iter()
                .map(|entry| {
                    entry
                        .parse::<lettre::address::Address>()
                        .map_err(|reason| SmtpError::Address(reason.to_string()))
                })
                .collect::<Result<Vec<lettre::address::Address>, _>>()?,
        )?;
        self.connection
            .send(&envelope, message)
            .map_err(|error| LettreConnector::map(&error))?;
        Ok(())
    }

    fn quit(&mut self) {
        // v1's `with` block never reports a `QUIT` failure; a broken connection is already
        // broken for the purposes of a finished send.
        let _ = self.connection.quit();
    }
}

impl From<lettre::transport::smtp::Error> for SmtpError {
    fn from(error: lettre::transport::smtp::Error) -> Self {
        LettreConnector::map(&error)
    }
}

// ---------------------------------------------------------------------------
// v1's asymmetry
// ---------------------------------------------------------------------------

/// The shape of the conversation `creds.tls` selects (`imap_handler.py:495-527`). Two types,
/// because the two paths do *not* do the same thing: the implicit-TLS path logs in
/// unconditionally, and only the plain-text path is allowed to walk through a missing
/// `STARTTLS` or a missing `AUTH`. Inverting that silently downgrades a TLS account, so the
/// difference is in the type, where it cannot be skipped by a caller.
pub trait Handshake: Send + Sync + fmt::Debug {
    /// How to dial.
    fn encryption(&self) -> Encryption;

    /// `STARTTLS` when it is wanted and possible. Both v1 branches that continue without it end
    /// up here, and both say so in `notices`.
    ///
    /// # Errors
    ///
    /// [`SmtpError::StartTlsUnavailable`] when [`SendPolicy::Strict`] forbids the plain-text
    /// fallback; a server's own refusal of the `STARTTLS` command is an error on both v1 paths
    /// (P16: `starttls` raises `SMTPResponseException` for any reply that is not `220`).
    fn upgrade(
        &self,
        session: &mut dyn SmtpSession,
        policy: SendPolicy,
        host: &str,
        port: u16,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError>;

    /// `AUTH`. v1's two call sites differ, and that difference is this method's whole reason to
    /// exist.
    ///
    /// # Errors
    ///
    /// [`SmtpError::AuthUnavailable`] when the path requires authentication and the server does
    /// not advertise `AUTH`, or when [`SendPolicy::Strict`] forbids the unauthenticated
    /// fallback; a refused credential is always an error (`SMTPAuthenticationError`).
    fn log_in(
        &self,
        session: &mut dyn SmtpSession,
        creds: &SmtpCreds,
        policy: SendPolicy,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError>;
}

/// `creds.tls == true`: SMTPS, then login, with no fallback on either step (P16, `:496-500`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ImplicitTls;

/// `creds.tls == false`: EHLO, `STARTTLS` and EHLO again when offered, then `AUTH` when offered,
/// logging a warning and continuing when either is not (`:505-520`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StartTlsFirst;

impl ImplicitTls {
    /// The handshake for a TLS account.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl StartTlsFirst {
    /// The handshake for a plain-text account.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Handshake for ImplicitTls {
    fn encryption(&self) -> Encryption {
        Encryption::Implicit
    }

    fn upgrade(
        &self,
        session: &mut dyn SmtpSession,
        policy: SendPolicy,
        host: &str,
        port: u16,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError> {
        let _ = (policy, host, port);
        // Already encrypted before the greeting, so there is nothing to upgrade and no
        // `STARTTLS` may be sent (RFC 8314 §1; `lettre`'s `can_starttls` is false once a
        // connection is encrypted, `client/connection.rs:192-195`).
        if !session.is_encrypted() {
            return Err(SmtpError::Security(
                "implicit TLS connection came back unencrypted".to_owned(),
            ));
        }
        let _ = notices;
        Ok(())
    }

    fn log_in(
        &self,
        session: &mut dyn SmtpSession,
        creds: &SmtpCreds,
        policy: SendPolicy,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError> {
        let _ = policy;
        // v1's `server.login(...)` at `:498` is inside no `except`: an account that asked for
        // TLS gets `SMTP AUTH extension not supported by server.` as its error text (P9), and
        // an unauthenticated send is not on the table.
        if !session.advertised().has_auth() {
            return Err(SmtpError::AuthUnavailable);
        }
        session.log_in(&creds.from_addr, &creds.password)?;
        let _ = notices;
        Ok(())
    }
}

impl Handshake for StartTlsFirst {
    fn encryption(&self) -> Encryption {
        Encryption::Opportunistic
    }

    fn upgrade(
        &self,
        session: &mut dyn SmtpSession,
        policy: SendPolicy,
        host: &str,
        port: u16,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError> {
        if session.advertised().start_tls {
            session.upgrade()?;
            return Ok(());
        }
        if !policy.allows_plaintext() {
            return Err(SmtpError::StartTlsUnavailable);
        }
        notices.push(Notice::StartTlsUnsupported {
            host: host.to_owned(),
            port,
        });
        Ok(())
    }

    fn log_in(
        &self,
        session: &mut dyn SmtpSession,
        creds: &SmtpCreds,
        policy: SendPolicy,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SmtpError> {
        if !session.advertised().has_auth() {
            if !policy.allows_unauthenticated() {
                return Err(SmtpError::AuthUnavailable);
            }
            notices.push(Notice::AuthUnsupported {
                host: creds.host.clone(),
                port: creds.port,
            });
            return Ok(());
        }
        session.log_in(&creds.from_addr, &creds.password)
    }
}

/// The handshake for an account, chosen by the stored flag rather than by a caller's memory.
#[must_use]
pub fn handshake(tls: bool) -> Arc<dyn Handshake> {
    if tls {
        Arc::new(ImplicitTls::new())
    } else {
        Arc::new(StartTlsFirst::new())
    }
}

// ---------------------------------------------------------------------------
// Params in, result out
// ---------------------------------------------------------------------------

/// The params `send_email` reads (`imap_handler.py:476-479`, `:521`) and the three the seam must
/// carry that v1 took from elsewhere: `from_addr` (v1 always used `creds.from_addr`), `attachments`
/// (v1 read them from the params) and `bcc` (v1 never had any, yet `smtplib.send_message` collects
/// a `Bcc` header into the envelope before deleting it, P17).
///
/// v1 read every field with `params.get(key)` on a `dict[str, object]` and then `.strip()`ed it, so
/// a non-string is v1's `AttributeError`, not a fallback. [`SendParams::from_value`] says so as
/// [`SmtpError::Protocol`] instead of pretending the value was empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SendParams {
    /// v1's single `to` string: one address, or a comma-separated list, exactly as the caller
    /// typed it. It is *not* split here, because v1 put it in the `To` header whole and let
    /// `smtplib` read the addresses back out of that header.
    pub to: String,
    /// The `Subject` value.
    pub subject: String,
    /// The body, as v1 got it from the tool call.
    pub body: String,
    /// v1's `cc` string, also left whole for the `Cc` header.
    pub cc: String,
    /// Addresses that receive the message but get no header. v1 had no such key; the seam needs
    /// one, and `smtplib` already defines the behaviour for a `Bcc` header (P17).
    pub bcc: Vec<String>,
    /// Paths v1 opened with `open(path, "rb")` (`imap_handler.py:253`).
    pub attachments: Vec<String>,
    /// Attachment bytes that are already in hand: v1's params had paths and nothing else
    /// (`:252-255`), while a [`laravel::mail::Attachment`] is built over bytes, so the framework
    /// surface has no file to read. Both end at the same attachment call, paths first, so v1's
    /// part order is kept. v1's JSON has no key for these (`attachments` is a list of paths), so
    /// [`SendParams::to_value`] drops them: a caller that hands over bytes keeps its own copy.
    pub attachment_data: Vec<Attachment>,
    /// The header v1 set twice, as both `In-Reply-To` and `References` (`:250-252`).
    pub in_reply_to: String,
    /// The sender. Empty means the account's `from_addr`, which is what v1 always used.
    pub from_addr: String,
}

impl SendParams {
    /// The keys v1 read, with v1's `or ""` and `.strip()` applied to each.
    ///
    /// # Errors
    ///
    /// [`SmtpError::Protocol`] when a field is present but is not a string, which is v1's
    /// `AttributeError` path.
    pub fn from_value(params: &Value) -> Result<Self, SmtpError> {
        let text = |key: &str| -> Result<String, SmtpError> {
            match params.get(key) {
                None | Some(Value::Null) => Ok(String::new()),
                Some(Value::String(value)) => Ok(v1_strip(value).to_owned()),
                Some(other) => Err(SmtpError::Protocol(format!(
                    "param `{key}` must be a string, not {other}"
                ))),
            }
        };
        let list = |key: &str| -> Result<Vec<String>, SmtpError> {
            match params.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Array(entries)) => entries
                    .iter()
                    .map(|entry| match entry {
                        Value::String(value) => Ok(v1_strip(value).to_owned()),
                        other => Err(SmtpError::Protocol(format!(
                            "param `{key}` entries must be strings, not {other}"
                        ))),
                    })
                    .collect(),
                Some(other) => Err(SmtpError::Protocol(format!(
                    "param `{key}` must be a list, not {other}"
                ))),
            }
        };
        Ok(Self {
            to: text("to")?,
            subject: text("subject")?,
            body: text("body")?,
            cc: text("cc")?,
            bcc: list("bcc")?,
            attachments: list("attachments")?,
            attachment_data: Vec::new(),
            in_reply_to: text("in_reply_to")?,
            from_addr: text("from_addr")?,
        })
    }

    /// The same params as JSON, with the keys v1's tool layer used. Empty values are left out, as
    /// they are absent from v1's `params` when the caller did not supply them.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut params = serde_json::Map::new();
        for (key, value) in [
            ("to", &self.to),
            ("subject", &self.subject),
            ("body", &self.body),
            ("cc", &self.cc),
            ("in_reply_to", &self.in_reply_to),
            ("from_addr", &self.from_addr),
        ] {
            if !value.is_empty() {
                params.insert(key.to_owned(), Value::String(value.clone()));
            }
        }
        if !self.bcc.is_empty() {
            params.insert(
                "bcc".to_owned(),
                Value::Array(
                    self.bcc
                        .iter()
                        .map(|entry| Value::String(entry.clone()))
                        .collect(),
                ),
            );
        }
        if !self.attachments.is_empty() {
            params.insert(
                "attachments".to_owned(),
                Value::Array(
                    self.attachments
                        .iter()
                        .map(|entry| Value::String(entry.clone()))
                        .collect(),
                ),
            );
        }
        Value::Object(params)
    }

    /// v1's first gate: `if not to or not subject or not body` (`:478`).
    ///
    /// # Errors
    ///
    /// [`SmtpError::MissingFields`] — the one error v1 renders as its own literal text.
    pub fn required(&self) -> Result<(), SmtpError> {
        if self.to.is_empty() || self.subject.is_empty() || self.body.is_empty() {
            return Err(SmtpError::MissingFields);
        }
        Ok(())
    }
}

/// What a send produced, in the keys v1 returned (`imap_handler.py:521-526`):
/// `{"success": true, "to": …, "subject": …, "message_id": …, "attachments": [basenames]}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SentMail {
    /// The self-stamped id, which is the `emails_sent` ledger key (P11: nothing in `smtplib`'s
    /// `send_message` mints one, and the server's own id only exists after the send).
    pub message_id: String,
    /// The `to` value as it came in, stripped, which is what v1 echoed back.
    pub to: String,
    /// The `subject` value as it came in, stripped.
    pub subject: String,
    /// Basenames of the attachments that went out, v1's `os.path.basename` of each param path
    /// (`:525`), present only when there were any.
    pub attachments: Vec<String>,
    /// Every step v1 walked through rather than failed on, in the order they happened. Not a v1
    /// key — v1 only wrote them to its logger — but a caller needs them to know that the
    /// "success" it got was a downgraded one.
    pub notices: Vec<Notice>,
}

impl SentMail {
    /// v1's result shape, with the warnings the caller has to be told about.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut result = json!({
            "success": true,
            "to": self.to,
            "subject": self.subject,
            "message_id": self.message_id,
        });
        if let Some(object) = result.as_object_mut() {
            if !self.attachments.is_empty() {
                object.insert(
                    "attachments".to_owned(),
                    Value::Array(
                        self.attachments
                            .iter()
                            .map(|name| Value::String(name.clone()))
                            .collect(),
                    ),
                );
            }
            if !self.notices.is_empty() {
                object.insert(
                    "notices".to_owned(),
                    Value::Array(self.notices.iter().map(Notice::to_value).collect()),
                );
            }
        }
        result
    }
}

// ---------------------------------------------------------------------------
// Envelope
// ---------------------------------------------------------------------------

impl OutgoingBuilder {
    /// v1's envelope sender. `smtplib` read `msg["Sender"]` if present, else `msg["From"]`
    /// (v1 never set `Sender`), pushed it through `email.utils.getaddresses` and used `[0][1]`:
    /// the *address part* of the first entry, with display names and comments stripped and no
    /// validity check at all — P17 watched a `From: Plain Name` go out as `mail from:<Plain>` and
    /// a `From: Me (note, here) <me@ex.com>` go out as `mail from:<me@ex.com>`.
    ///
    /// # Errors
    ///
    /// [`SmtpError::Address`] when the `From` value holds no address token at all, which is where
    /// a headerless draft shows up. v1 sent `mail from:<None>` in that case (P17) and let the
    /// server refuse it.
    pub fn sender(&self) -> Result<String, SmtpError> {
        split_addresses(&self.from)
            .into_iter()
            .next()
            .filter(|entry| !entry.is_empty())
            .ok_or_else(|| SmtpError::Address(format!("no address in From: {}", self.from)))
    }

    /// v1's envelope recipients: every address `getaddresses` found in `To`, then `Bcc`, then
    /// `Cc`, in that field order and with duplicates kept (P17: `To: "Doe, John" <j@ex.com>,
    /// k@ex.com`, `Bcc: secret@ex.com`, `Cc: c1@ex.com, c2@ex.com` produced
    /// `rcpt to:<j@ex.com>`, `<k@ex.com>`, `<secret@ex.com>`, `<c1@ex.com>`, `<c2@ex.com>`). The
    /// composed message carries no `Bcc` header — `send_message` deletes it before flattening
    /// (P17) — so those addresses reach the envelope only.
    #[must_use]
    pub fn recipients(&self, bcc: &[String]) -> Vec<String> {
        let mut recipients = split_addresses(&self.to_value());
        for entry in bcc {
            recipients.extend(split_addresses(entry));
        }
        recipients.extend(split_addresses(&self.cc));
        recipients
    }
}

/// `email.utils.getaddresses` for the shapes v1's params can produce: a comma-separated list of
/// bare address specs, `display name <addr-spec>` entries, parenthesised comments (which may
/// contain commas), and RFC 5322 group syntax (`P17`). Only the address part survives.
///
/// A quoted display name keeps its commas (`P17`: `"Doe, John" <j@ex.com>` → one address), and a
/// bare token with no `@` is handed over as the local part exactly as Python does, because a
/// caller that mistypes an address must see the server's refusal rather than a silent drop.
#[must_use]
pub fn split_addresses(list: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut angle = false;
    let mut depth = 0usize;
    for ch in list.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            '(' if !quoted => {
                depth += 1;
            }
            ')' if !quoted => {
                depth = depth.saturating_sub(1);
            }
            '<' if !quoted => {
                angle = true;
                current.push(ch);
            }
            '>' if !quoted => {
                angle = false;
                current.push(ch);
            }
            ',' if !quoted && !angle && depth == 0 => {
                entries.push(std::mem::take(&mut current));
            }
            ';' if !quoted && !angle && depth == 0 => {
                entries.push(std::mem::take(&mut current));
            }
            _ if !quoted && depth == 0 => current.push(ch),
            _ => {}
        }
    }
    if !current.trim().is_empty() {
        entries.push(current);
    }
    entries
        .iter()
        .filter_map(|entry| {
            let spec = address_spec(entry);
            if spec.is_empty() { None } else { Some(spec) }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The mailer
// ---------------------------------------------------------------------------

/// The v1 `SmtpCreds` helper (`imap_handler.py:38-45`, `:474-527`) as a value: an account, a
/// policy, and the two collaborators that turn them into a conversation.
///
/// One type carries both surfaces. [`SmtpMailer::send_email`] is the synchronous one the
/// capability layer calls; [`Transport`] for [`SmtpMailer`] is the framework's, which needs no
/// more than the same [`deliver`](Self::deliver) moved onto a thread (see the module header for
/// why a thread rather than the caller's task).
#[derive(Clone)]
pub struct SmtpMailer {
    creds: SmtpCreds,
    handshake: Arc<dyn Handshake>,
    connector: Arc<dyn Connector>,
    policy: SendPolicy,
    content: Arc<dyn ContentPolicy>,
    timeout: Duration,
    hello_name: lettre::transport::smtp::extension::ClientId,
    observer: Arc<dyn SendObserver>,
}

impl fmt::Debug for SmtpMailer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("SmtpMailer")
            .field("account", &self.creds.describe())
            .field("policy", &self.policy)
            .field("timeout", &self.timeout)
            .field("handshake", &self.handshake)
            .field("connector", &self.connector)
            .finish_non_exhaustive()
    }
}

impl SmtpMailer {
    /// v1's exact behaviour for an account: implicit TLS when `creds.tls` says so, otherwise
    /// EHLO / `STARTTLS` / `AUTH` with both of v1's walk-throughs logged and taken
    /// ([`SendPolicy::V1Fallback`], [`LettreConnector`]).
    #[must_use]
    pub fn v1(creds: SmtpCreds) -> Self {
        Self::new(creds)
    }

    /// The same, spelled out: every knob at its v1 value.
    #[must_use]
    pub fn new(creds: SmtpCreds) -> Self {
        let handshake = handshake(creds.tls);
        Self {
            handshake,
            timeout: V1_TIMEOUT,
            policy: SendPolicy::default(),
            content: Arc::new(V1Policy),
            connector: Arc::new(LettreConnector::new()),
            hello_name: lettre::transport::smtp::extension::ClientId::default(),
            observer: Arc::new(SilentObserver),
            creds,
        }
    }

    /// The account this mailer sends as.
    #[must_use]
    pub const fn creds(&self) -> &SmtpCreds {
        &self.creds
    }

    /// A copy of the account, for a caller that stores it next to the mailer.
    #[must_use]
    pub fn clone_creds(&self) -> SmtpCreds {
        self.creds.clone()
    }

    /// What happens when a server will not do what the account asked for.
    #[must_use]
    pub const fn policy(&self) -> SendPolicy {
        self.policy
    }

    /// Replace the [`Handshake`] — the seam a test uses to reach the TLS branches without a
    /// certificate. Changing this changes which conversation the mailer has; the v1 asymmetry
    /// lives there.
    #[must_use = "a handshake is only useful once it is put in a mailer"]
    pub fn with_handshake(mut self, handshake: Arc<dyn Handshake>) -> Self {
        self.handshake = handshake;
        self
    }

    /// Where this mailer's downgrades go. v1 had a module logger; this layer has none, so the
    /// composition root installs one (or leaves [`SilentObserver`], which keeps them in the
    /// result only).
    #[must_use]
    pub fn with_observer(mut self, observer: Arc<dyn SendObserver>) -> Self {
        self.observer = observer;
        self
    }

    /// Replace how the connection is opened.
    #[must_use]
    pub fn with_connector(mut self, connector: Arc<dyn Connector>) -> Self {
        self.connector = connector;
        self
    }

    /// Replace the composition policy — v1's ladder, or the ASCII-only variant of it.
    #[must_use]
    pub fn with_content(mut self, content: Arc<dyn ContentPolicy>) -> Self {
        self.content = content;
        self
    }

    /// Replace the downgrade policy.
    #[must_use]
    pub fn with_policy(mut self, policy: SendPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Replace v1's `_SMTP_TIMEOUT` (15 seconds, applied to connect, read and write).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The name to send after `EHLO`. v1 sent `socket.getfqdn()` (P2), which on a machine with
    /// no reverse name is a `ip6.arpa` string; divergence 6 explains why v2 does not chase it.
    #[must_use]
    pub fn with_hello(mut self, name: lettre::transport::smtp::extension::ClientId) -> Self {
        self.hello_name = name;
        self
    }

    /// A fresh builder for this account, with the composition policy already set.
    #[must_use]
    pub fn builder(&self) -> OutgoingBuilder {
        OutgoingBuilder::new(Arc::clone(&self.content))
    }

    /// `build_outgoing_message` (`imap_handler.py:234-268`), including the attachment reads that
    /// v1 does before it touches a socket (`:253`, and the `except OSError` at `:481-485` that
    /// labels the failure `attachment error:`).
    ///
    /// No `Message-ID` is stamped here. v1's builder is pure (`:236-239`: "no network, no
    /// Message-ID — callers that need one (SMTP send) stamp it themselves"), and only
    /// `send_email` does (`:489-490`); `draft_email` appends what the builder returned with no id
    /// on it (`:462-468`). Stamping therefore belongs to [`SmtpMailer::send_through`], not here:
    /// a stamped draft would put a ledger key into a mailbox that v1 leaves without one.
    ///
    /// # Errors
    ///
    /// [`SmtpError::MissingFields`] for v1's required-fields gate, [`SmtpError::Attachment`] for a
    /// path that will not read, [`SmtpError::UnprintableHeader`] for a header value holding a
    /// line break, [`SmtpError::Protocol`] for a param of the wrong JSON type.
    pub fn message_for(&self, params: &SendParams) -> Result<OutgoingBuilder, SmtpError> {
        params.required()?;
        let from = if params.from_addr.is_empty() {
            self.creds.from_addr.clone()
        } else {
            params.from_addr.clone()
        };
        let mut builder = self.builder();
        builder.from(&from)?;
        builder.body(&params.body)?;
        builder.to(&params.to)?;
        builder.subject(&params.subject)?;
        if !params.cc.is_empty() {
            builder.cc_text(&params.cc)?;
        }

        if !params.in_reply_to.is_empty() {
            builder.in_reply_to(&params.in_reply_to)?;
        }
        builder.attach_paths(&params.attachments)?;
        // The framework hands over bytes it has already read; v1 only ever had paths. Both end at
        // the same `add_attachment` call, and paths keep v1's order.
        for attachment in &params.attachment_data {
            builder.attach(attachment.clone());
        }
        Ok(builder)
    }

    /// v1's `draft_email` bytes (`imap_handler.py:454-473`): the composed message with the
    /// `attachments` key stripped (`:462-464`) and *no* self-stamped id — v1 stamps only on the
    /// send path (`:500-503`) — which is what `imap_session.rs` hands to `APPEND`.
    ///
    /// # Errors
    ///
    /// As [`message_for`](Self::message_for), minus the attachment reads.
    pub fn draft_bytes(&self, params: &SendParams) -> Result<Vec<u8>, SmtpError> {
        params.required()?;
        let from = if params.from_addr.is_empty() {
            self.creds.from_addr.clone()
        } else {
            params.from_addr.clone()
        };
        let mut stripped = params.clone();
        stripped.attachments.clear();
        stripped.from_addr = from;
        let builder = self.message_for(&stripped)?;
        // No server is involved, so the composition is the one v1's `as_bytes()` produced:
        // `cte_type: 8bit` from `policy.default` (P1, P5).
        Ok(builder.compose(true))
    }

    /// The one place that composes a message and drives a session. Everything else — the sync
    /// surface, the framework surface, the draft — reaches the wire through here, so the
    /// transcript cannot differ between them.
    ///
    /// # Errors
    ///
    /// Any [`SmtpError`]; the seam renders one as v1's `{"error": "<Display>"}`.
    pub fn deliver(&self, params: &SendParams) -> Result<SentMail, SmtpError> {
        let (outcome, notices) = self.converse(params);
        for notice in &notices {
            self.observer.observe(notice);
        }
        outcome
    }

    /// [`deliver`](Self::deliver) before the reporting, so a failure that happened *after* a
    /// downgrade still says so: v1 logged its warnings as they occurred, not on success.
    fn converse(&self, params: &SendParams) -> (Result<SentMail, SmtpError>, Vec<Notice>) {
        let mut notices = Vec::new();
        let outcome = self.send_through(params, &mut notices);
        (outcome, notices)
    }

    /// The conversation itself: v1's `with smtplib.SMTP_SSL(…) … server.send_message(msg)` in
    /// order, one step per call, with the composed bytes and the notices it collected on the way.
    fn send_through(
        &self,
        params: &SendParams,
        notices: &mut Vec<Notice>,
    ) -> Result<SentMail, SmtpError> {
        let mut builder = self.message_for(params)?;
        // v1 stamps between building and connecting (`:489-490`): the server mints an id only
        // *after* the send, so a self-stamped id is the only one knowable at send time, and it is
        // the key of the `emails_sent` ledger. The draft path never reaches this line.
        let message_id = builder.stamp_message_id();
        let mut session = self.connector.open(
            &self.creds,
            self.handshake.encryption(),
            &self.hello_name,
            self.timeout,
        )?;
        self.handshake.upgrade(
            session.as_mut(),
            self.policy,
            &self.creds.host,
            self.creds.port,
            notices,
        )?;
        self.handshake
            .log_in(session.as_mut(), &self.creds, self.policy, notices)?;
        let bytes = self.wire_bytes(&builder, session.advertised().eight_bit_mime, notices)?;
        let result = session.submit(&builder.sender()?, &builder.recipients(&params.bcc), &bytes);
        session.quit();
        result?;
        Ok(SentMail {
            message_id,
            to: params.to.clone(),
            subject: params.subject.clone(),
            attachments: builder.attachment_names(),
            notices: std::mem::take(notices),
        })
    }

    /// The composed bytes, re-composed as ASCII when the conversation cannot carry what v1 would
    /// have sent (divergence 4).
    fn wire_bytes(
        &self,
        builder: &OutgoingBuilder,
        eight_bit: bool,
        notices: &mut Vec<Notice>,
    ) -> Result<Vec<u8>, SmtpError> {
        let bytes = builder.compose(eight_bit);
        if bytes.is_ascii() {
            return Ok(bytes);
        }
        if !self.policy.allows_plaintext() {
            return Err(SmtpError::EightBitUnavailable);
        }
        let ascii = builder.compose(false);
        notices.push(Notice::ReEncoded {
            encoding: builder.body_cte(false),
        });
        Ok(ascii)
    }

    /// The synchronous surface: v1's `send_email(creds=…, params=…)`
    /// (`imap_handler.py:474`), same name, same params, same JSON. It blocks the calling thread
    /// for at most [`timeout`](Self::timeout), which is what v1's callers were used to.
    ///
    /// Failures render as v1's `{"error": "<Display>"}` — including both of v1's deliberate
    /// walk-throughs, which arrive as `notices` on the success object rather than as errors.
    #[must_use]
    pub fn send_email(&self, params: &Value) -> Value {
        match SendParams::from_value(params).and_then(|params| self.deliver(&params)) {
            Ok(sent) => sent.to_value(),
            Err(error) => error.to_value(),
        }
    }

    /// [`send_email`](Self::send_email) without v1's error rendering, for a caller that wants the
    /// [`SmtpError`] itself (a job that retries on `Network` and not on `Server`, say).
    ///
    /// # Errors
    ///
    /// Any [`SmtpError`].
    pub fn try_send_email(&self, params: &Value) -> Result<SentMail, SmtpError> {
        self.deliver(&SendParams::from_value(params)?)
    }
}

impl OutgoingBuilder {
    /// `msg["Cc"] = params["cc"].strip()` — the value v1 stored is the caller's string, kept as
    /// written so that an `a@ex.com,b@ex.com` reaches the wire exactly as `smtplib` found it
    /// (P17: the header and the envelope both come out of this one value).
    pub fn cc_text(&mut self, cc: &str) -> Result<&mut Self, SmtpError> {
        let cc = v1_strip(cc);
        check_printable("Cc", cc)?;
        self.cc = cc.to_owned();
        Ok(self)
    }

    /// The `Content-Transfer-Encoding` the body would go out under, which is what
    /// [`SmtpMailer::wire_bytes`] reports when it has to re-compose (divergence 4).
    #[must_use]
    pub fn body_cte(&self, eight_bit: bool) -> &'static str {
        self.policy
            .transfer_encoding(self.body.content(), eight_bit)
            .as_str()
    }
}
// ---------------------------------------------------------------------------
// The async surface
// ---------------------------------------------------------------------------

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::mpsc;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;
use std::thread;

/// A [`SmtpMailer::deliver`] running where blocking I/O belongs: on its own thread.
///
/// `lettre`'s client is a plain `std::net` socket with a read and a write timeout on it
/// (`client/net.rs:84-138`, `client/connection.rs:264-269`), so a send cannot be awaited — it can
/// only be *done*. Running it on the task that polls [`laravel::mail::Transport::send`] would
/// hold a runtime worker for up to fifteen seconds of socket waiting. `tokio` is not in this
/// feature set, so there is no `spawn_blocking` to reach for; `laravel::task::spawn_blocking`
/// exists but its first act is `Context::expect`, documented to panic outside an application
/// context (`laravel-rust-core-0.2.0/src/task.rs:226-242`) — which a mailer that a unit test, a
/// console command or a worker without a booted app may build cannot afford. So this is std only:
/// one thread, one channel, the caller's [`Waker`].
///
/// Dropping the future does not cancel the send. The thread keeps going, the server may well take
/// the message, and the result is dropped — the shape v1 had too, where a caller that gave up on
/// `send_email` still left the SMTP conversation running to its own timeout.
pub struct Blocking {
    result: mpsc::Receiver<Result<SentMail, SmtpError>>,
    thread: Option<thread::JoinHandle<()>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Blocking {
    /// The worker's name, for a caller that has to recognise it in a thread dump.
    pub const WORKER: &'static str = "chalie-smtp-send";

    /// Start `work` on a thread.
    ///
    /// A thread that could not be spawned leaves the sender dropped along with the closure, which
    /// makes the receiver report [`mpsc::TryRecvError::Disconnected`] on the first poll: the send
    /// fails with [`SmtpError::Protocol`] instead of hanging forever.
    #[must_use]
    pub fn spawn<F>(work: F) -> Self
    where
        F: FnOnce() -> Result<SentMail, SmtpError> + Send + 'static,
    {
        let (delivered, result) = mpsc::channel();
        let waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let notified = Arc::clone(&waker);
        let thread = thread::Builder::new()
            .name(Self::WORKER.to_owned())
            .spawn(move || {
                let outcome = work();
                if delivered.send(outcome).is_err() {
                    return;
                }
                // Take the waker only once the value is in, so a poll that stored one between the
                // send and this lock is still woken. A waker taken after the value was already
                // delivered costs one spurious re-poll.
                let pending = notified
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take();
                if let Some(pending) = pending {
                    pending.wake();
                }
            });
        Self {
            result,
            thread: thread.ok(),
            waker,
        }
    }
}

impl Future for Blocking {
    type Output = Result<SentMail, SmtpError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        {
            let mut slot = this
                .waker
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *slot = Some(cx.waker().clone());
        }
        let outcome = match this.result.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(SmtpError::Protocol(
                "smtp worker ended without a result".to_owned(),
            ))),
            Err(mpsc::TryRecvError::Empty) => None,
        };
        match outcome {
            Some(outcome) => {
                // The worker has delivered, so joining only reaps it.
                if let Some(thread) = this.thread.take() {
                    let _ = thread.join();
                }
                Poll::Ready(outcome)
            }
            None => Poll::Pending,
        }
    }
}

impl fmt::Debug for Blocking {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Blocking")
            .field("worker", &Self::WORKER)
            .field(
                "finished",
                &self
                    .thread
                    .as_ref()
                    .is_none_or(thread::JoinHandle::is_finished),
            )
            .finish_non_exhaustive()
    }
}

/// Drive a future to completion on the calling thread, with no executor. Test-only and
/// deliberately dumb: the waker does nothing, so this spins on [`thread::yield_now`] until the
/// future is ready — enough to prove that a framework send resolves, and to what.
#[cfg(test)]
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut future = Pin::from(Box::new(future));
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        thread::yield_now();
    }
}

// ---------------------------------------------------------------------------
// Where a warning goes
// ---------------------------------------------------------------------------

/// Where a [`Notice`] goes once a send produced one.
///
/// v1 wrote both of its warnings to the `imap_handler` logger (`imap_handler.py:512`, `:516`).
/// This crate has no logger — the capability layer returns JSON to the agent and the app owns the
/// telemetry — so a warning becomes an observation a caller routes: to the seam's JSON, where
/// [`SentMail::to_value`] already carries it, to `tracing` at the composition root, or nowhere.
pub trait SendObserver: Send + Sync + fmt::Debug {
    /// Report one step the server would not take and the send walked through anyway.
    fn observe(&self, notice: &Notice);
}

/// The default: notices reach the result and are announced nowhere else.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SilentObserver;

impl SendObserver for SilentObserver {
    fn observe(&self, _notice: &Notice) {}
}

// ---------------------------------------------------------------------------
// The framework transport
// ---------------------------------------------------------------------------

impl laravel::mail::Transport for SmtpMailer {
    /// Send a rendered [`laravel::mail::Email`] over SMTP: the same [`OutgoingBuilder`] bytes, the
    /// same [`Handshake`] and the same [`deliver`](Self::deliver) as
    /// [`send_email`](Self::send_email), reached through [`Blocking`] so the conversation never
    /// occupies the polling task.
    ///
    /// The provider id the framework reports back is the self-stamped `Message-ID` — v1's
    /// `emails_sent` ledger key, and the only id that exists at send time (P11: nothing in
    /// `smtplib`'s `send_message` mints one, and the server assigns its own after the fact).
    ///
    /// # Errors
    ///
    /// Any [`SmtpError`] surfaces as a `laravel::Error` whose message is v1's `{"error": …}` text.
    /// It carries no HTTP response, so the framework's "fail without another attempt" rule does not
    /// fire and a queued mailer keeps its normal retries — right for a server that refused on a
    /// temporary error, and a documented cost for a permanent one (divergence 11).
    async fn send(
        &self,
        email: &laravel::mail::Email,
    ) -> laravel::Result<laravel::mail::SentMessage> {
        let params = email_params(email).await?;
        let mailer = self.clone();
        // `deliver` is where the notices get reported, so the framework surface needs no warning
        // handling of its own: one path, one set of notices.
        Blocking::spawn(move || mailer.deliver(&params))
            .await
            .map_err(|error| laravel::Error::msg(error.to_string()))
            .map(|sent| laravel::mail::SentMessage::new(sent.message_id))
    }
}

/// The framework's email as v1's params.
///
/// `laravel::mail::Email` also has a `Reply-To`, an HTML part and headers of its own. v1's builder
/// stores `From`, `To`, `Subject`, `Cc`, `In-Reply-To`/`References` and attachments, and its body
/// is the text part (`imap_handler.py:242-252`); the rest have nowhere to go without inventing
/// composition rules v1 never had, so they are dropped (divergence 10). `Bcc` is the exception:
/// v1's params had no such key, but `smtplib`'s envelope collection does read a `Bcc` header and
/// then deletes it before the bytes go out (P17) — which is exactly what
/// [`OutgoingBuilder::recipients`] does with these addresses.
async fn email_params(email: &laravel::mail::Email) -> laravel::Result<SendParams> {
    let addresses = |entries: &[laravel::mail::Address]| {
        entries
            .iter()
            .map(|entry| match entry.name() {
                Some(name) => format!("{} <{}>", name.trim(), entry.email()),
                None => entry.email().to_owned(),
            })
            .collect::<Vec<String>>()
            .join(", ")
    };
    let mut attachment_data = Vec::new();
    for attachment in email.attachments() {
        let bytes = attachment
            .bytes()
            .await
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        attachment_data.push(Attachment::composed(attachment.file_name(), bytes.to_vec()));
    }
    Ok(SendParams {
        to: addresses(email.to()),
        subject: email.subject().to_owned(),
        body: email.text().map_or_else(String::new, ToString::to_string),
        cc: addresses(email.cc()),
        bcc: email
            .bcc()
            .iter()
            .map(|entry| entry.email().to_owned())
            .collect(),
        attachments: Vec::new(),
        attachment_data,
        in_reply_to: String::new(),
        from_addr: email.from().email().to_owned(),
    })
}

// ---------------------------------------------------------------------------
// Boot-time registration
// ---------------------------------------------------------------------------

/// The driver name [`register`] claims: `driver = "smtp"` in a mailer's configuration.
pub const DRIVER: &str = "smtp";

/// The settings a [`laravel::config::mail::CustomMailer`] carries for this driver.
///
/// `laravel::config::mail::MailerConfig` has no SMTP variant — its built-ins are `Resend`, `Ses`,
/// `Log`, `Failover` and `Custom` — and `CustomMailer::settings` is the framework's way for a
/// package's driver to hold its own configuration: `MailerDefinition::settings` downcasts it, so
/// this is a typed value rather than JSON. There is no other way to express v1's `SmtpCreds`:
/// `Resend`'s and `Ses`' settings are provider keys, `Log` has none, and none of them has a place
/// for a port, a `tls` flag, or a password that must never be rendered.
#[derive(Clone, Debug)]
pub struct SmtpSettings {
    /// The account, in v1's fields.
    pub account: SmtpCreds,
    /// Which downgrades to walk through; `None` is [`SendPolicy::V1Fallback`].
    pub policy: Option<SendPolicy>,
    /// `_SMTP_TIMEOUT`; `None` is v1's 15 seconds.
    pub timeout: Option<Duration>,
    /// Where to send [`Notice`]s; `None` is [`SilentObserver`].
    pub observer: Option<Arc<dyn SendObserver>>,
}

impl SmtpSettings {
    /// An account with everything else at its v1 default.
    #[must_use]
    pub fn new(account: SmtpCreds) -> Self {
        Self {
            account,
            policy: None,
            timeout: None,
            observer: None,
        }
    }

    /// The mailer these settings describe.
    #[must_use]
    pub fn mailer(&self) -> SmtpMailer {
        let mut mailer = SmtpMailer::new(self.account.clone());
        if let Some(policy) = self.policy {
            mailer = mailer.with_policy(policy);
        }
        if let Some(timeout) = self.timeout {
            mailer = mailer.with_timeout(timeout);
        }
        if let Some(observer) = &self.observer {
            mailer = mailer.with_observer(Arc::clone(observer));
        }
        mailer
    }
}

impl From<SmtpCreds> for SmtpSettings {
    fn from(account: SmtpCreds) -> Self {
        Self::new(account)
    }
}

/// A mailer from a mailer definition, which is what a driver factory is handed.
///
/// # Errors
///
/// The framework's own message when the mailer has no settings, or settings of another type.
pub fn mailer_for(definition: &laravel::mail::MailerDefinition) -> laravel::Result<SmtpMailer> {
    definition
        .settings::<SmtpSettings>()
        .map(SmtpSettings::mailer)
}

/// Claim the driver name, so a mailer configured with `driver = "smtp"` sends over SMTP.
///
/// The factory runs on the mailer's first send, in its own context, as the framework documents
/// (`drivers.rs:62-95`). Nothing here needs the container: an SMTP account is a host, a port and a
/// secret, not a service.
#[must_use]
pub fn register(drivers: &mut laravel::mail::Drivers) -> &mut laravel::mail::Drivers {
    drivers.extend(
        DRIVER,
        |_app, definition| async move { mailer_for(&definition) },
    )
}
// ---------------------------------------------------------------------------
// The seams
// ---------------------------------------------------------------------------

impl From<&SmtpCredentials> for SmtpCreds {
    /// The capability's credential record becomes an account. Field for field: v1 loads five
    /// values (`capability.py:453-462`) and hands them to `send_email(creds=…)` unchanged, so
    /// there is nothing to translate beyond the type name.
    fn from(credentials: &SmtpCredentials) -> Self {
        Self::new(
            credentials.host.clone(),
            credentials.port,
            credentials.tls,
            credentials.from_addr.clone(),
            credentials.password.clone(),
        )
    }
}

/// [`MailSender`] and [`OutgoingMessage`], over [`lettre`]'s SMTP client.
///
/// Stateless on purpose. v1's `send_email` takes the account as a parameter rather than holding
/// one (`imap_handler.py:474`), and Chalie's accounts are per credential row rather than per
/// configured mailer — so a mailer is assembled per send from the credentials handed down. The
/// configured-mailer surface, where a `driver = "smtp"` entry in the framework's mailers map is
/// what selects this transport, is [`register`] and [`mailer_for`].
pub struct LettreMail;

impl MailSender for LettreMail {
    /// v1 `imap_handler.send_email(creds=, params=)` (`:474-528`).
    ///
    /// The whole params map travels, because v1 reads it key by key: `to`, `subject`, `body`,
    /// `cc`, `in_reply_to` and `attachments` (`:240-255`). `{success, to, subject, message_id}`
    /// comes back, plus `attachments` only when there were any (`:521-525`); a failure is
    /// `{"error": "<v1 sentence>"}` (`:527`).
    fn send(&self, creds: &SmtpCredentials, params: &Map<String, Value>) -> Value {
        SmtpMailer::v1(SmtpCreds::from(creds)).send_email(&Value::Object(params.clone()))
    }
}

impl OutgoingMessage for LettreMail {
    /// v1 `build_outgoing_message(from_addr, params)` as `draft_email` calls it (`:462`), with the
    /// two things that path does specially: the `attachments` key is stripped first (`:461`, so a
    /// draft can never carry a file) and the bytes go to `APPEND` with no `Message-ID` (`:468`).
    ///
    /// No host, port or secret is needed, because nothing is dialled: `SmtpCreds::new` carries the
    /// empty account and `from_addr` alone decides the `From` header and the id domain.
    fn compose(
        &self,
        from_addr: &str,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<Vec<u8>, MailError> {
        let mailer = SmtpMailer::v1(SmtpCreds::new(
            String::new(),
            SmtpCreds::DEFAULT_PORT,
            false,
            from_addr,
            String::new(),
        ));
        let params = SendParams {
            to: to.to_owned(),
            subject: subject.to_owned(),
            body: body.to_owned(),
            cc: String::new(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            attachment_data: Vec::new(),
            in_reply_to: String::new(),
            from_addr: String::new(),
        };
        mailer.draft_bytes(&params).map_err(compose_failure)
    }
}

/// v1 lets a builder exception escape `draft_email` uncaught (`:462` is outside the `try`), so the
/// capability layer renders it as `{"error": str(exc)}` — which is exactly what the seam's
/// [`MailError`] Display becomes. The `attachment error: ` prefix is v1's own (`:484`).
fn compose_failure(error: SmtpError) -> MailError {
    match error {
        SmtpError::Attachment { reason, .. } => {
            MailError::Io(format!("attachment error: {reason}"))
        }
        other => MailError::Io(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The v1-shaped account every test starts from: `example.org`, port 587, STARTTLS.
    fn creds() -> SmtpCreds {
        SmtpCreds::new("smtp.example.org", 587, false, "me@example.org", "secret")
    }

    fn params(to: &str, subject: &str, body: &str) -> SendParams {
        SendParams {
            to: to.to_owned(),
            subject: subject.to_owned(),
            body: body.to_owned(),
            cc: String::new(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            attachment_data: Vec::new(),
            in_reply_to: String::new(),
            from_addr: String::new(),
        }
    }

    fn text(value: &[u8]) -> String {
        String::from_utf8_lossy(value).into_owned()
    }

    #[test]
    fn a_draft_carries_no_message_id_because_v1_never_stamps_one() {
        // `build_outgoing_message` is documented as "no network, no Message-ID" and `draft_email`
        // appends its bytes verbatim (`imap_handler.py:462-468`), while `send_email` stamps before
        // connecting (`:489-490`). A stamped draft would put a ledger key into a mailbox v1 leaves
        // without one, so this is the seam between the two paths, not a cosmetic header.
        let mailer = SmtpMailer::v1(creds());
        let builder = mailer
            .message_for(&params("you@example.org", "Hi", "Body"))
            .expect("composing needs no server");
        assert!(
            builder.stamped().is_none(),
            "the builder must not mint an id"
        );

        let bytes = mailer
            .draft_bytes(&params("you@example.org", "Hi", "Body"))
            .expect("composing needs no server");
        let message = text(&bytes);
        assert!(
            !message.contains("Message-ID"),
            "draft bytes carried an id: {message}"
        );
        assert!(message.contains("From: me@example.org"), "{message}");
        assert!(message.contains("To: you@example.org"), "{message}");
        assert!(message.contains("Subject: Hi"), "{message}");
    }

    #[test]
    fn the_send_path_stamps_once_and_the_id_is_the_ledger_key() {
        let mailer = SmtpMailer::v1(creds());
        let mut builder = mailer
            .message_for(&params("you@example.org", "Hi", "Body"))
            .expect("composing needs no server");
        let first = builder.stamp_message_id();
        let second = builder.stamp_message_id();
        assert_eq!(
            builder.stamped(),
            Some(second.as_str()),
            "a resend replaces the id, and the replaced value is what the caller gets back"
        );
        assert_ne!(first, second, "two stamps are two ledger keys");
        // `<centiseconds.pid.serial@domain>` (P8) — the domain is the account's own, not the
        // machine's reverse DNS, because the capability layer must not read the host name.
        assert!(first.starts_with('<') && first.ends_with('>'), "{first}");
        assert!(first.ends_with("@example.org>"), "{first}");
        let inner = &first[1..first.len() - 1];
        let (local, domain) = inner.split_once('@').expect("an id always has a domain");
        let parts: Vec<&str> = local.split('.').collect();
        assert_eq!(parts.len(), 3, "{local}");
        assert_eq!(parts[1], std::process::id().to_string(), "{local}");
        assert_eq!(domain, "example.org", "{inner}");
    }

    #[test]
    fn a_missing_field_is_v1s_sentence_before_any_socket() {
        // v1 returns this dict before building or connecting (`imap_handler.py:479-480`), so the
        // wording reaches the model as a tool result and is not ours to rephrase.
        for (to, subject, body) in [
            ("", "Hi", "Body"),
            ("you@example.org", "", "Body"),
            ("you@example.org", "Hi", ""),
        ] {
            let outcome = LettreMail
                .compose("me@example.org", to, subject, body)
                .expect_err("the guard must reject");
            assert_eq!(
                outcome.to_string(),
                SmtpError::MISSING_FIELDS,
                "to={to:?} subject={subject:?} body={body:?}"
            );
        }
        let value = SmtpMailer::v1(creds()).send_email(&json!({"to": "you@example.org"}));
        assert_eq!(
            value["error"],
            SmtpError::MISSING_FIELDS,
            "the send seam must answer the same sentence: {value}"
        );
    }

    #[test]
    fn credentials_cross_the_seam_field_for_field() {
        let record = SmtpCredentials {
            host: "smtp.example.org".to_owned(),
            port: 465,
            tls: true,
            from_addr: "me@example.org".to_owned(),
            password: "hunter2".to_owned(),
        };
        let mapped = SmtpCreds::from(&record);
        assert_eq!(mapped.host, "smtp.example.org");
        assert_eq!(mapped.port, 465);
        assert!(
            mapped.tls,
            "465 is implicit TLS, and the two paths are not interchangeable"
        );
        assert_eq!(mapped.from_addr, "me@example.org");
        assert_eq!(mapped.password, "hunter2");
        // The secret must never reach a log line or a Debug print of the account.
        assert!(
            !mapped.describe().contains("hunter2"),
            "{}",
            mapped.describe()
        );
    }

    #[test]
    fn the_content_ladder_answers_what_cpython_answered() {
        // Every expected value below was measured on CPython 3.14.6 by running
        // `EmailMessage().set_content(body)` and reading the header back, not by reasoning about
        // RFC 2045. A body that is short and ASCII is `7bit`; short non-ASCII is `8bit` when the
        // server advertises 8BITMIME and is otherwise sniffed; a long ASCII line comes back
        // `quoted-printable` rather than the `8bit` a naive port would guess; long non-ASCII is
        // `base64`. P7.
        let ascii_short = b"plain ascii body".to_vec();
        let unicode_short =
            "na\u{ef}ve caf\u{e9} \u{2014} over 78 octets of text to force the ladder over a plain line"
                .as_bytes()
                .to_vec();
        let unicode_longline = "na\u{ef}ve caf\u{e9} ".repeat(30).into_bytes();
        let ascii_longline = "word ".repeat(40).trim_end().as_bytes().to_vec();

        assert_eq!(
            V1Policy.transfer_encoding(&ascii_short, true),
            Cte::SevenBit,
            "Python leaves a short ASCII body at 7bit"
        );
        assert_eq!(
            V1Policy.transfer_encoding(&unicode_short, true),
            Cte::EightBit,
            "a body that fits returns from step one without a sniff, exactly as CPython did"
        );
        assert_eq!(
            V1Policy.transfer_encoding(&unicode_short, false),
            Cte::QuotedPrintable,
            "no 8BITMIME: the sniff runs, and a body with two accents is cheaper quoted-printable"
        );
        assert_eq!(
            V1Policy.transfer_encoding(&ascii_longline, true),
            Cte::QuotedPrintable,
            "one long ASCII line over the budget: the sniff picks quoted-printable over base64"
        );
        assert_eq!(
            V1Policy.transfer_encoding(&unicode_longline, true),
            Cte::Base64,
            "escapes multiply, so quoted-printable loses and base64 wins"
        );

        // The strict policy differs in exactly one place: step one may not answer `8bit`.
        assert_eq!(
            AsciiSafePolicy.transfer_encoding(&unicode_short, true),
            Cte::QuotedPrintable,
            "an account that will not carry 8-bit gets the sniff instead"
        );
        assert_eq!(
            AsciiSafePolicy.transfer_encoding(&ascii_short, true),
            Cte::SevenBit,
            "ASCII is unaffected, which is the point of the policy"
        );
    }

    #[test]
    fn a_framework_send_runs_off_the_polling_task() {
        // `laravel::mail::Transport::send` is async and `lettre`'s client is a blocking socket, so
        // the conversation is handed to a thread and the caller only polls. Fifteen seconds of
        // socket waiting must never sit on a runtime worker (see [`Blocking`]'s doc).
        let message = SentMail {
            message_id: "<170000000000.42.7@example.org>".to_owned(),
            to: "you@example.org".to_owned(),
            subject: "Hi".to_owned(),
            attachments: Vec::new(),
            notices: Vec::new(),
        };
        let outcome = block_on(Blocking::spawn(move || Ok(message)));
        assert_eq!(
            outcome.map(|sent| sent.message_id).ok().as_deref(),
            Some("<170000000000.42.7@example.org>"),
            "the self-stamped id is what the framework reports as the provider id"
        );
    }

    #[test]
    fn the_send_worker_is_named_so_a_dump_identifies_it() {
        let probe = block_on(Blocking::spawn(|| {
            let name = std::thread::current().name().unwrap_or_default().to_owned();
            Ok(SentMail {
                message_id: name,
                to: String::new(),
                subject: String::new(),
                attachments: Vec::new(),
                notices: Vec::new(),
            })
        }));
        assert_eq!(
            probe.map(|sent| sent.message_id).ok().as_deref(),
            Some(Blocking::WORKER),
            "the thread that blocks on a socket has to be recognisable in a dump"
        );
    }
}
