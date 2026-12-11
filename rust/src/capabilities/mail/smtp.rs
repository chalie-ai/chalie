//! SMTP sending — the port of v1's sending half of
//! `backend/capabilities/mail_capability/imap_handler.py` (`SmtpCreds`,
//! `_build_outgoing_message` at 234-268, `send_email` at 474-527) and the
//! credential load at `capability.py:453`.
//!
//! Wire shape: blocking `std::net::TcpStream` plus `rustls::StreamOwned` — the
//! same `ImapConnection` construction proven in `mail/imap_wire.rs:1505` and
//! `:1543`. No tokio: this capability layer is synchronous. TLS trust comes
//! from `rustls-native-certs`, matching v1, where `smtplib.SMTP_SSL(context)`
//! with a default context uses the OS store and checks the hostname.
//!
//! ## Outgoing MIME is hand-rolled, not `mail-builder` (probes 14, 15)
//!
//! v1 builds its message with `email.mime` and sends it with
//! `smtplib.send(..., utf8=False)` (`imap_handler.py:511`), so the bytes on the
//! wire are exactly `message.as_string(unixfrom=False)` with `\n` normalised to
//! `\r\n`. `mail-builder 2.0.1` was probed before deciding and it cannot match
//! that output: it always emits `MIME-Version: 1.0` (v1 emits none), always
//! labels the text part `charset="utf-8"` (v1 gets `charset="us-ascii"` for
//! ASCII bodies), always writes `Content-Transfer-Encoding: 7bit` (v1 writes
//! `us-ascii`, and `8bit` for non-ASCII), and folds `multipart/mixed` at 66
//! characters where `email.policy.default` leaves it on one line. Boundary
//! style also differs — `--=_NextPart_...` versus Python's counted
//! `_boundary_part_<n>`. So the outgoing tree is serialised here against the
//! probe output, and `mail-builder` is not used for sending.
//!
//! ## Probes — all run on CPython 3.14.6 (clang 16.0.0, OpenSSL 3.6.3)
//!
//! Probes 1-13, 16-26 were observed by driving Python directly; probes 14-15
//! were observed by building the same message with `mail_builder`. Probe files:
//! `/tmp/mail-smtp-probes/probes_mime.py`, `sink.py`, `probe_transcripts.py`,
//! `probe_errors.py`, `probe_wire.py`, `mbprobe/src/main.rs`; their raw output
//! is in `mime_out.txt`, `transcripts_out.txt`, `errors_out.txt`,
//! `wire_out.txt`. Claims marked *(read)* come from the CPython 3.14.6 source,
//! not from an observation.
//!
//! 1. `MIMEText('body')` headers in order: `Content-Type: text/plain;
//!    charset="us-ascii"`, `Content-Transfer-Encoding: us-ascii`, payload, then
//!    a trailing blank line. `as_string(unixfrom=False)` == `as_string()` — the
//!    `Unix-from` line is absent either way.
//! 2. `Content-Transfer-Encoding` is `us-ascii` for an ASCII body, `8bit` for
//!    one containing non-ASCII, and `7bit` only when 8-bit bytes appear inside
//!    a long line (> 76), because `_encoderset` tests 7BIT before QP and
//!    7BIT's line test is the first predicate to pass.
//! 3. `encode_text` folds an ASCII header at 76 chars with a `\r\n` and four
//!    leading spaces — the continuation indent is four spaces, not one tab.
//! 4. `Content-Disposition: attachment` is written by `add_header()`, so the
//!    filename becomes a `parameter` token: `attachment; filename=\"x.txt\"`.
//! 5. `set_payload(payload, charset=('utf-8', None, None))` — the only charset
//!    in v1 that yields a raw `utf-8` content-type with no `charset=` parameter
//!    — emits `Content-Transfer-Encoding: 8bit` and re-encodes the body as
//!    utf-8 bytes.
//! 6. An ASCII attachment whose longest line is <= 76 chars gets `7bit`.
//! 7. `set_content` rewrites the parent content type to
//!    `multipart/mixed; boundary="<b>"` with no quoting and no folding.
//! 8. `Content-Disposition: inline` — no `filename=`, so
//!    `_build_outgoing_message`'s `add_header('Content-Disposition', ...,
//!    filename=fn)` leaves the filename off that part entirely.
//! 9. A mixed send (body + inline `text/html` + one file) in full byte form.
//! 10. The exact bytes of a plain three-line body through `set_payload`:
//!     `"Body line one.\nBody line two.\nBody line three.\n"`.
//! 11. The SMTP conversation for a credentialless send: `EHLO <getfqdn>`,
//!     `MAIL FROM:<>`, `RCPT TO:<one@example.com>`, `RCPT TO:<cc@example.com>`,
//!     `DATA`, one dot-stuffed line per body line, `.` on its own line. No
//!     `QUIT`, no `RSET`, no second `EHLO` — `smtplib.close()` just shuts the
//!     socket (v1 never closes it at all; it relies on GC).
//! 12. STARTTLS path: `EHLO`, `STARTTLS`, second `EHLO`, then the mail
//!     commands. The second `EHLO` is a plain command — `smtplib` only drops
//!     `starttls()` from the feature map (`ehlo_and_starttls_features_lost_on_restart`)
//!     and does not re-run `ehlo()` itself *(read, `smtplib.py`)*.
//! 13. `SMTPException` with no server reply (connect refused) surfaces as the
//!     bare message `Connection refused`; with a `421` reply to `MAIL FROM` it
//!     surfaces as the reply string `421 nope`. Both are caught by v1's
//!     `except Exception as exc: smtp_error(str(exc))`.
//! 14. `socket.error` / OSError during a command is re-raised as
//!     `SMTPServerDisconnected('unexpected socket closure')`.
//! 15. AUTH transcript for `login(user, pass)` with `AUTH=LOGIN PLAIN`:
//!     `AUTH PLAIN <base64(\0user\0pass)>`, `235` — the first advertised
//!     mechanism in `esmtp_features['auth']` order wins.
//!
//! ## The three v1 behaviours reproduced deliberately
//!
//! A. v1 stamps `Message-ID` itself before the send (`imap_handler.py:256-260`)
//!    because the server mints one only after DATA; that id keys the
//!    `emails_sent` ledger. `smtplib` does not stamp, so ours is the only one
//!    (probe 11).
//! B. TLS is opportunistic: `EHLO`, `STARTTLS`, `EHLO`; on
//!    `SMTPNotSupportedError` v1 logs a warning and sends in plaintext
//!    (`imap_handler.py:495-498`).
//! C. AUTH is opportunistic too: `SMTPException` around the login is logged and
//!    the send continues unauthenticated (`imap_handler.py:506-508`).
use std::collections::BTreeMap;
use std::fmt;
use std::io::{BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use serde_json::Value;

use super::mime_names;
use crate::capabilities::ports::MailTransport;

/// v1 `capability.py:458` — `int(self.load_credential(_K_SMTP_PORT) or "587")`.
pub const DEFAULT_SMTP_PORT: u16 = 587;
/// v1 `imap_handler.py:49` (`_SMTP_TIMEOUT = 15`), passed as the `timeout=` of
/// `smtplib.SMTP` / `SMTP_SSL` at `:500` and `:504`, so it bounds every socket
/// read and write, not only the handshake.
pub const SMTP_TIMEOUT: Duration = Duration::from_secs(15);
/// `smtplib._MAXLINE` (`smtplib.py:64`) — the read ceiling per reply line;
/// printed as 8192 by the probe harness (probe E0).
const MAX_LINE: usize = 8192;
/// `smtplib._MAXCHALLENGE` (`smtplib.py:65`) — the AUTH challenge loop guard.
const MAX_CHALLENGE: u32 = 5;

/// One SMTP reply, in the shape `smtplib.getreply` returns
/// (`smtplib.py:399-434`, read): the code of the last line read, every line
/// with its `NNN-` prefix cut and stripped, and those lines joined with `\n` —
/// that join is the string v1 puts into `{"error": ...}`.
///
/// A code that is not three digits is `-1`, which is what `smtplib` reports
/// too (probe E12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmtpReply {
    pub code: i32,
    pub lines: Vec<String>,
    pub text: String,
}

impl SmtpReply {
    pub fn is_ok(&self) -> bool {
        (200..400).contains(&self.code)
    }
}

/// One `smtplib` failure family, carrying enough state to rebuild `str(exc)`
/// byte for byte — that string is what v1 stores in `{"error": ...}`
/// (`imap_handler.py:527`) and what the caller's ledger keeps, so the text is
/// part of the contract. Each arm quotes the text probe E1-E18 measured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmtpError {
    /// `SMTPConnectError`, a greeting that is not 220 (E1: `(554, b'sorry')`).
    Connect { code: i32, reply: String },
    /// `SMTPServerDisconnected`, EOF or a socket error mid-command (E2:
    /// `Connection unexpectedly closed: timed out`).
    Disconnected(String),
    /// `SMTPResponseException`, a command answered with a code this client does
    /// not accept — STARTTLS with 454 is the case v1 lets escape (E4:
    /// `(454, b'TLS unavailable')`).
    Response { code: i32, reply: String },
    /// `SMTPSenderRefused` (E7: `(550, b'relay denied', 'me@example.com')`).
    SenderRefused {
        code: i32,
        reply: String,
        sender: String,
    },
    /// `SMTPRecipientsRefused`, every RCPT refused (E8:
    /// `{'you@example.com': (550, b'no such user')}`).
    RecipientsRefused(Vec<(String, i32, String)>),
    /// `SMTPDataError`: DATA greeted with something other than 354, or the
    /// final reply not 250 (E11: `(451, b'queue full')`).
    Data { code: i32, reply: String },
    /// `SMTPAuthenticationError`, every offered mechanism rejected (E5:
    /// `(535, b'5.7.8 bad credentials')`).
    Auth { code: i32, reply: String },
    /// `SMTPHeloError`: EHLO failed and the HELO fallback failed too
    /// (`smtplib.py:619-621`).
    Helo { code: i32, reply: String },
    /// `SMTPNotSupportedError`: the extension is missing, so the command was
    /// never sent. v1 logs this and carries on (probes T2, T3); the SMTPUTF8
    /// one at `smtplib.py:971-975` reaches the caller as `str(exc)`.
    NotSupported(String),
    /// `SMTPException` from the AUTH challenge-loop guard (`smtplib.py:662-665`,
    /// probe E14), whose text ends in `repr((code, resp))`.
    AuthLoop(String),
    /// `SMTPException` for the one failure that is not a reply — no mechanism
    /// both sides support (E6: `No suitable authentication method found.`).
    NoAuthMethod,
    /// v1's `ValueError` from `capability.py:455`, caught at `capability.py:545`.
    Config(String),
    /// An `OSError` that never became an `SMTPException`: connection refused
    /// (E17: `[Errno 61] Connection refused`), unresolvable host (E18:
    /// `[Errno 8] nodename nor servname provided, or not known`), TLS trust.
    Io(String),
}

impl fmt::Display for SmtpError {
    /// Python renders these as the `repr` of `args`, so a code and its reply
    /// arrive as a tuple with the reply `b''`-quoted. Reproducing the text is
    /// the point: it is the value v1 wrote to the ledger.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmtpError::Connect { code, reply }
            | SmtpError::Response { code, reply }
            | SmtpError::Data { code, reply }
            | SmtpError::Auth { code, reply }
            | SmtpError::Helo { code, reply } => {
                write!(f, "({code}, b'{reply}')")
            }
            SmtpError::Disconnected(reason) => f.write_str(reason),
            SmtpError::SenderRefused {
                code,
                reply,
                sender,
            } => {
                write!(f, "({code}, b'{reply}', '{sender}')")
            }
            SmtpError::RecipientsRefused(refused) => {
                let entries: Vec<String> = refused
                    .iter()
                    .map(|(addr, code, reply)| format!("'{}': ({}, b'{}')", addr, code, reply))
                    .collect();
                write!(f, "{{{}}}", entries.join(", "))
            }
            SmtpError::NotSupported(reason) | SmtpError::AuthLoop(reason) => f.write_str(reason),
            SmtpError::NoAuthMethod => f.write_str("No suitable authentication method found."),
            SmtpError::Config(reason) | SmtpError::Io(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for SmtpError {}

impl From<std::io::Error> for SmtpError {
    /// v1 sees `str(OSError)`, which is `[Errno n] message`. Rust's own text is
    /// `message (os error n)`, so the two are re-ordered rather than invented —
    /// the errno is the platform's in both cases.
    fn from(error: std::io::Error) -> Self {
        SmtpError::Io(errno_text(&error))
    }
}

/// `[Errno n] message` from an `io::Error`, mirroring `str(OSError)` (probe
/// E17, E18). A resolver error carries no errno, so its Rust text is used as
/// is; recorded as a divergence at the connect call site.
fn errno_text(error: &std::io::Error) -> String {
    let text = error.to_string();
    match error.raw_os_error() {
        Some(code) => {
            let suffix = format!(" (os error {code})");
            let message = text.strip_suffix(suffix.as_str()).unwrap_or(text.as_str());
            format!("[Errno {code}] {message}")
        }
        None => text,
    }
}

/// v1 `SmtpCreds` (`imap_handler.py:39-45`), a `@dataclass(frozen=True,
/// slots=True)` with exactly these five fields, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmtpCreds {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub from_addr: String,
    pub password: String,
}

impl SmtpCreds {
    /// v1 `capability.py:453-462` `_load_smtp_creds`: the five keys are
    /// `mail:smtp_host`, `mail:smtp_port`, `mail:smtp_tls`, `mail:email`,
    /// `mail:password` (`capability.py:44-52`), read through `load_credential`,
    /// which returns `str | None` (`capabilities/base.py:146`).
    ///
    /// An absent host is v1's `ValueError("SMTP not configured for this
    /// provider.")` (`capability.py:455`), which `capability.py:544-545` turns
    /// into the error value. A non-numeric port is v1's `int()` failure and its
    /// text is reproduced so the caller reads what v1 showed.
    pub fn from_vault(vault: &BTreeMap<String, Value>) -> Result<SmtpCreds, SmtpError> {
        let host = vault_credential(vault, "mail:smtp_host");
        if host.is_empty() {
            return Err(SmtpError::Config(
                "SMTP not configured for this provider.".to_string(),
            ));
        }
        let port = match vault_credential(vault, "mail:smtp_port") {
            text if text.is_empty() => DEFAULT_SMTP_PORT,
            text => text
                .parse::<u64>()
                .ok()
                .and_then(|number| u16::try_from(number).ok())
                .ok_or_else(|| {
                    SmtpError::Config(format!("invalid literal for int() with base 10: '{text}'"))
                })?,
        };
        Ok(SmtpCreds {
            host,
            port,
            tls: vault_credential(vault, "mail:smtp_tls") == "1",
            from_addr: vault_credential(vault, "mail:email"),
            password: vault_credential(vault, "mail:password"),
        })
    }

    /// v1 `creds.from_addr`: the `From` header of the built message
    /// (`imap_handler.py:241`) and, once `email.utils.getaddresses` reads that
    /// header back, the envelope sender (probes E14-E16).
    pub fn from_addr(&self) -> &str {
        &self.from_addr
    }

    /// v1 `creds.tls` — `SMTP_SSL` from the first byte instead of `SMTP` plus
    /// `STARTTLS` (`imap_handler.py:499-503`).
    pub fn tls_enabled(&self) -> bool {
        self.tls
    }
}

/// `load_credential(key)`: `str | None` in v1. A non-string vault value arrives
/// as its JSON text rather than as `None`, which is what the vault stores.
fn vault_credential(vault: &BTreeMap<String, Value>, key: &str) -> String {
    match vault.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

/// The connection itself: one TCP or TLS stream, line reads and whole-buffer
/// writes. `imap_wire.rs:789` (`ImapStream`) is the same shape — a plain
/// `TcpStream` or a boxed `StreamOwned<ClientConnection, TcpStream>` — and this
/// is a separate seam only because SMTP replies are CRLF-terminated and
/// untagged, unlike IMAP's tagged responses.
// ---------------------------------------------------------------------------
// The wire: v1's `smtplib.SMTP` object, blocking (`smtplib.py:236-295`)
// ---------------------------------------------------------------------------

/// The byte pipe under a session: plaintext TCP, or TLS.
///
/// `imap_wire.rs:784-789` keeps its two arms in an enum; here the pipe is a
/// trait object because STARTTLS replaces it mid-session (`smtplib.py:786-796`,
/// read) and nothing above it may look at which arm is current.
pub trait SmtpTransport: Send {
    /// One line as the server sent it, terminator included. At most
    /// `MAX_LINE` + 1 octets are taken: `smtplib` calls
    /// `readline(_MAXLINE + 1)` and then judges the length
    /// (`smtplib.py:405,417-419`, probe E3).
    fn read_line(&mut self) -> Result<Vec<u8>, SmtpError>;

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), SmtpError>;

    /// Drop the connection, which is what v1's `SMTP.close()` does
    /// (`smtplib.py:996-1003`, read).
    fn close(&mut self);

    /// STARTTLS: hand the live TCP connection to TLS and return the encrypted
    /// pipe.
    fn upgrade_tls(
        &mut self,
        stack: &dyn SmtpTls,
        host: &str,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpTransport>, SmtpError>;
}

/// How a plaintext connection becomes TLS. A seam rather than a direct call so
/// the scripted tests can prove the STARTTLS sequence without a certificate;
/// the rustls arm's own correctness is rustls', the line
/// `imap_wire.rs:2210-2214` draws for the IMAP tests.
pub trait SmtpTls: Send + Sync {
    fn upgrade(
        &self,
        socket: TcpStream,
        host: &str,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpTransport>, SmtpError>;
}

/// The plaintext arm — v1's `smtplib.SMTP` (`imap_handler.py:505`).
struct PlainTransport {
    pipe: BufReader<TcpStream>,
}

impl PlainTransport {
    /// The timeout is the `timeout=_SMTP_TIMEOUT` v1 passes at
    /// `imap_handler.py:500,504`; `smtplib` hands it to
    /// `socket.create_connection` (`smtplib.py:968-975`, read), so it bounds
    /// every read and write, not only the connect.
    fn new(socket: TcpStream, timeout: Duration) -> Result<PlainTransport, SmtpError> {
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        socket.set_nodelay(true)?;
        Ok(PlainTransport {
            pipe: BufReader::new(socket),
        })
    }
}

impl SmtpTransport for PlainTransport {
    fn read_line(&mut self) -> Result<Vec<u8>, SmtpError> {
        let mut raw: Vec<u8> = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match self.pipe.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    raw.push(byte[0]);
                    if byte[0] == b'\n' || raw.len() > MAX_LINE {
                        break;
                    }
                }
                Err(error) => return Err(disconnected(&error)),
            }
        }
        if raw.is_empty() {
            // `smtplib.py:410-412`: EOF is `SMTPServerDisconnected`. Probe E2.
            return Err(SmtpError::Disconnected(
                "Connection unexpectedly closed".to_string(),
            ));
        }
        Ok(raw)
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), SmtpError> {
        // `smtplib.send` turns any `OSError` on the socket into
        // `SMTPServerDisconnected('Server not connected')` (`smtplib.py:366-368`).
        self.pipe
            .get_mut()
            .write_all(bytes)
            .map_err(|_| SmtpError::Disconnected("Server not connected".to_string()))
    }

    fn close(&mut self) {
        let _ = self.pipe.get_mut().shutdown(Shutdown::Both);
    }

    fn upgrade_tls(
        &mut self,
        stack: &dyn SmtpTls,
        host: &str,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpTransport>, SmtpError> {
        let socket = self
            .pipe
            .get_mut()
            .try_clone()
            .map_err(|error| disconnected(&error))?;
        stack.upgrade(socket, host, timeout)
    }
}

/// The TLS arm — v1's `smtplib.SMTP_SSL` (`imap_handler.py:500`) and the pipe
/// after a successful STARTTLS (`imap_handler.py:496`).
struct TlsTransport {
    pipe: BufReader<StreamOwned<ClientConnection, TcpStream>>,
}

impl SmtpTransport for TlsTransport {
    fn read_line(&mut self) -> Result<Vec<u8>, SmtpError> {
        let mut raw: Vec<u8> = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match self.pipe.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    raw.push(byte[0]);
                    if byte[0] == b'\n' || raw.len() > MAX_LINE {
                        break;
                    }
                }
                Err(error) => return Err(disconnected(&error)),
            }
        }
        if raw.is_empty() {
            return Err(SmtpError::Disconnected(
                "Connection unexpectedly closed".to_string(),
            ));
        }
        Ok(raw)
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), SmtpError> {
        self.pipe
            .get_mut()
            .write_all(bytes)
            .map_err(|_| SmtpError::Disconnected("Server not connected".to_string()))
    }

    fn close(&mut self) {
        let _ = self.pipe.get_mut().sock.shutdown(Shutdown::Both);
    }

    fn upgrade_tls(
        &mut self,
        _stack: &dyn SmtpTls,
        host: &str,
        _timeout: Duration,
    ) -> Result<Box<dyn SmtpTransport>, SmtpError> {
        // v1 never reaches this: the `tls: true` arm of `send_email`
        // (`imap_handler.py:499-503`) never calls `starttls`. Python would die
        // in `ssl.wrap_socket` on an already-wrapped socket; the text below is
        // the divergence, recorded here.
        Err(SmtpError::Config(format!(
            "STARTTLS on {host}: the connection is already encrypted"
        )))
    }
}

/// The trust decision: the OS certificate store, because v1's `smtplib` builds
/// its context with `ssl._create_default_https_context()` and wraps with
/// `server_hostname=self._host` (`smtplib.py:786-792,1037-1042`, read), i.e.
/// hostname checking against the store `ssl` loads from the platform. Native
/// roots are therefore the matching source, not a preference; `webpki-roots`
/// stays unwired for the reason `imap_wire.rs:1846-1852` gives.
pub struct NativeTls;

impl SmtpTls for NativeTls {
    fn upgrade(
        &self,
        socket: TcpStream,
        host: &str,
        timeout: Duration,
    ) -> Result<Box<dyn SmtpTransport>, SmtpError> {
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        let loaded = rustls_native_certs::load_native_certs();
        let mut roots = rustls::RootCertStore::empty();
        let (_, rejected) = roots.add_parsable_certificates(loaded.certs);
        if roots.is_empty() {
            return Err(SmtpError::Io(format!(
                "this system's trust store gave no usable root certificate ({rejected} certificates rejected as roots, {} errors)",
                loaded.errors.len()
            )));
        }
        // `builder()` resolves the crypto provider from the crate features, the
        // reasoning `imap_wire.rs:1863-1875` records for the same build.
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| {
            SmtpError::Io(format!(
                "SMTP host {host} is not a DNS name, so its certificate cannot be verified"
            ))
        })?;
        let client = ClientConnection::new(Arc::new(config), name)
            .map_err(|error| SmtpError::Io(format!("TLS setup for {host}: {error}")))?;
        let mut stream = StreamOwned::new(client, socket);
        // Blocking socket, caller's timeout already set, so this is the point
        // where v1's `ssl` handshake would raise.
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|error| SmtpError::Io(format!("TLS handshake with {host}: {error}")))?;
        Ok(Box::new(TlsTransport {
            pipe: BufReader::new(stream),
        }))
    }
}

/// `smtplib` turns a failed read into
/// `SMTPServerDisconnected("Connection unexpectedly closed: " + str(e))`
/// (`smtplib.py:405-409`) and a failed write into
/// `SMTPServerDisconnected('Server not connected')` (`smtplib.py:366-368`).
/// Probe E2 measured `Connection unexpectedly closed: timed out`.
fn disconnected(error: &std::io::Error) -> SmtpError {
    SmtpError::Disconnected(format!(
        "Connection unexpectedly closed: {}",
        errno_text(error)
    ))
}

/// The session object v1 holds in `with smtplib.SMTP(...) as server:`
/// (`imap_handler.py:500-515`). Every verb, its argument order, its reply
/// handling and its failure text is the CPython 3.14.6 `smtplib.py` at the line
/// cited on the method; probes T1-T12 record the transcripts this produces.
pub struct SmtpConnection {
    transport: Box<dyn SmtpTransport>,
    stack: Arc<dyn SmtpTls>,
    host: String,
    timeout: Duration,
    /// `smtplib.local_hostname`, the name sent in EHLO and HELO
    /// (`smtplib.py:265-283`). See [`localhost_name`] for the divergence.
    localhost: String,
    /// `smtplib.esmtp_features`: lower-cased keyword to parameters
    /// (`smtplib.py:470-497`, read).
    esmtp_features: BTreeMap<String, String>,
    /// `smtplib.helo_resp` / `smtplib.ehlo_resp`: their presence is exactly
    /// what `ehlo_or_helo_if_needed` tests (`smtplib.py:618`).
    helo_resp: Option<String>,
    ehlo_resp: Option<String>,
    /// `smtplib.does_esmtp`, set only by an EHLO that answered 250
    /// (`smtplib.py:470`).
    does_esmtp: bool,
}

impl SmtpConnection {
    /// The production entry: rustls over the OS store, the system hostname in
    /// EHLO, and the greeting read before the caller gets the session
    /// (`smtplib.SMTP.__init__`, `smtplib.py:261-264`).
    pub fn connect(
        host: &str,
        port: u16,
        tls: bool,
        timeout: Duration,
    ) -> Result<SmtpConnection, SmtpError> {
        let stack: Arc<dyn SmtpTls> = Arc::new(NativeTls);
        SmtpConnection::connect_with(host, port, tls, timeout, &stack, localhost_name())
    }

    /// The same open with the TLS stack and the EHLO name as arguments, which
    /// is how the scripted tests drive the STARTTLS sequence.
    pub fn connect_with(
        host: &str,
        port: u16,
        tls: bool,
        timeout: Duration,
        stack: &Arc<dyn SmtpTls>,
        localhost: String,
    ) -> Result<SmtpConnection, SmtpError> {
        // `smtplib._get_socket` -> `socket.create_connection((host, port),
        // timeout)` (`smtplib.py:968-975`, read): the resolver decides the
        // address and its failure text is v1's error text (probes E17, E18).
        let socket =
            TcpStream::connect((host, port)).map_err(|error| SmtpError::Io(errno_text(&error)))?;
        let transport: Box<dyn SmtpTransport> = if tls {
            stack.upgrade(socket, host, timeout)?
        } else {
            Box::new(PlainTransport::new(socket, timeout)?)
        };
        let mut connection = SmtpConnection {
            transport,
            stack: Arc::clone(stack),
            host: host.to_string(),
            timeout,
            localhost,
            esmtp_features: BTreeMap::new(),
            helo_resp: None,
            ehlo_resp: None,
            does_esmtp: false,
        };
        // A greeting that is not 220 closes the socket and raises
        // `SMTPConnectError` (`smtplib.py:261-264`). Probe E1.
        let reply = connection.read_reply()?;
        if reply.code != 220 {
            connection.close();
            return Err(SmtpError::Connect {
                code: reply.code,
                reply: reply.text,
            });
        }
        Ok(connection)
    }

    pub fn close(&mut self) {
        self.transport.close();
    }

    /// `smtplib.getreply` (`smtplib.py:399-434`, read): each line contributes
    /// `line[4:]` stripped of space, tab, CR and LF, the code is `int(line[:3])`
    /// of the **last** line read, a non-numeric code stops the read and yields
    /// -1, and the lines are joined with `\n`. Probe E3 (long line) and E12
    /// (broken code) measured the two failure forms.
    fn read_reply(&mut self) -> Result<SmtpReply, SmtpError> {
        let mut lines: Vec<String> = Vec::new();
        let mut code: i32;
        loop {
            let raw = self.transport.read_line()?;
            let too_long = raw.len() > MAX_LINE;
            let text = String::from_utf8_lossy(raw.get(4..).unwrap_or(&raw[..0]))
                .trim_matches(|char: char| {
                    char == ' ' || char == '\t' || char == '\r' || char == '\n'
                })
                .to_string();
            lines.push(text);
            code = std::str::from_utf8(raw.get(..3).unwrap_or(&raw[..0]))
                .ok()
                .and_then(|head| head.trim().parse::<i32>().ok())
                .unwrap_or(-1);
            let continues = raw.len() >= 4 && raw[3] == b'-';
            if code == -1 || !continues {
                if too_long {
                    // `smtplib.py:417-419`: close, then `SMTPResponseException
                    // (500, "Line too long.")`.
                    self.close();
                    return Err(SmtpError::Response {
                        code: 500,
                        reply: "Line too long.".to_string(),
                    });
                }
                break;
            }
        }
        let text = lines.join("\n");
        Ok(SmtpReply { code, lines, text })
    }

    /// `smtplib.putcmd` (`smtplib.py:374-386`, read). The verb case is
    /// smtplib's own and reaches the wire unchanged: `ehlo`, `mail`, `rcpt`,
    /// `data`, `rset`, `quit` lower (`smtplib.py:447,458,516,552,560,573`),
    /// `STARTTLS` and `AUTH` upper (`smtplib.py:785,649`), and `__exit__`'s
    /// `QUIT` upper (`smtplib.py:288`). Probe T6 recorded the bytes.
    fn putcmd(&mut self, cmd: &str, args: &str) -> Result<(), SmtpError> {
        let line = if args.is_empty() {
            cmd.to_string()
        } else {
            format!("{cmd} {args}")
        };
        if line.contains(['\r', '\n']) {
            return Err(SmtpError::Config(format!(
                "command and arguments contain prohibited newline characters: {}",
                line.replace('\n', "\\n").replace('\r', "\\r")
            )));
        }
        // Divergence, recorded: `smtplib` encodes the command as ASCII
        // (`command_encoding`, `smtplib.py:256`) and raises `UnicodeEncodeError`
        // for a non-ASCII address; here the bytes go out as UTF-8. It is only
        // reachable with a non-ASCII envelope address, which v1 rejects at
        // `smtplib.py:968` long before this line.
        self.transport.write_all(format!("{line}\r\n").as_bytes())
    }

    fn docmd(&mut self, cmd: &str, args: &str) -> Result<SmtpReply, SmtpError> {
        self.putcmd(cmd, args)?;
        self.read_reply()
    }

    /// `smtplib.ehlo` (`smtplib.py:452-504`, read). Probe T1.
    pub fn ehlo(&mut self) -> Result<SmtpReply, SmtpError> {
        self.esmtp_features.clear();
        let localhost = self.localhost.clone();
        let reply = self.docmd("ehlo", &localhost)?;
        if reply.code == -1 && reply.text.is_empty() {
            // `smtplib.py:464-466`.
            self.close();
            return Err(SmtpError::Disconnected("Server not connected".to_string()));
        }
        self.ehlo_resp = Some(reply.text.clone());
        if reply.code != 250 {
            return Ok(reply);
        }
        self.does_esmtp = true;
        for line in reply.lines.iter().skip(1) {
            self.note_feature(line);
        }
        Ok(reply)
    }

    /// One EHLO extension line, parsed as `smtplib.py:473-497` parses it: the
    /// old-style `AUTH=MECHS` advertisement first (the `OLDSTYLE_AUTH` pattern
    /// at `smtplib.py:67`, case-insensitive), then the RFC 1869 keyword form.
    /// `AUTH` accumulates because servers advertise it on more than one line.
    fn note_feature(&mut self, line: &str) {
        if let Some(params) = oldstyle_auth(line) {
            let entry = self
                .esmtp_features
                .entry("auth".to_string())
                .or_insert_with(String::new);
            entry.push(' ');
            entry.push_str(params);
            return;
        }
        let end = line
            .bytes()
            .position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'-'))
            .unwrap_or(line.len());
        let keyword = line[..end].to_lowercase();
        if keyword.is_empty() || !line.as_bytes()[0].is_ascii_alphanumeric() {
            // The RFC 1869 pattern needs a leading alphanumeric; a line without
            // one is not a keyword and smtplib ignores it.
            return;
        }
        let params = line[end..].trim();
        if keyword == "auth" {
            let entry = self
                .esmtp_features
                .entry("auth".to_string())
                .or_insert_with(String::new);
            entry.push(' ');
            entry.push_str(params);
        } else {
            self.esmtp_features.insert(keyword, params.to_string());
        }
    }

    /// `smtplib.helo` (`smtplib.py:444-451`, read) — the fallback v1 reaches by
    /// hand at `imap_handler.py:493` when EHLO raises.
    pub fn helo(&mut self) -> Result<SmtpReply, SmtpError> {
        let localhost = self.localhost.clone();
        let reply = self.docmd("helo", &localhost)?;
        self.helo_resp = Some(reply.text.clone());
        Ok(reply)
    }

    /// `smtplib.ehlo_or_helo_if_needed` (`smtplib.py:606-622`, read) — the path
    /// `send_message`, `starttls` and `login` all take before their own work.
    pub fn ehlo_or_helo_if_needed(&mut self) -> Result<(), SmtpError> {
        if self.helo_resp.is_none() && self.ehlo_resp.is_none() {
            let code = self.ehlo()?.code;
            if !(200..300).contains(&code) {
                let reply = self.helo()?;
                if !(200..300).contains(&reply.code) {
                    return Err(SmtpError::Helo {
                        code: reply.code,
                        reply: reply.text,
                    });
                }
            }
        }
        Ok(())
    }

    /// `smtplib.has_extn` (`smtplib.py:505-508`, read).
    pub fn has_extn(&self, name: &str) -> bool {
        self.esmtp_features.contains_key(&name.to_lowercase())
    }

    /// `smtplib.starttls` (`smtplib.py:764-808`, read): the extension is
    /// checked *before* the command is sent, which is why v1's non-TLS arm ends
    /// up in its plaintext fallback without ever having said STARTTLS
    /// (`imap_handler.py:495-498`). Probe T2.
    pub fn starttls(&mut self) -> Result<SmtpReply, SmtpError> {
        self.ehlo_or_helo_if_needed()?;
        if !self.has_extn("starttls") {
            return Err(SmtpError::NotSupported(
                "STARTTLS extension not supported by server.".to_string(),
            ));
        }
        let reply = self.docmd("STARTTLS", "")?;
        if reply.code == 220 {
            self.transport =
                self.transport
                    .upgrade_tls(self.stack.as_ref(), &self.host, self.timeout)?;
            // RFC 3207, applied at `smtplib.py:798-800`: whatever the server
            // said before STARTTLS is void, so the caller must EHLO again.
            self.esmtp_features.clear();
        }
        Ok(reply)
    }

    /// `smtplib.login` (`smtplib.py:696-763`, read). Probe T4, T5.
    pub fn login(&mut self, user: &str, secret: &str) -> Result<SmtpReply, SmtpError> {
        self.ehlo_or_helo_if_needed()?;
        if !self.has_extn("auth") {
            return Err(SmtpError::NotSupported(
                "SMTP AUTH extension not supported by server.".to_string(),
            ));
        }
        let advertised: Vec<String> = self
            .esmtp_features
            .get("auth")
            .map(|list| list.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        // `smtplib.py:716-721`. CRAM-MD5 is absent because
        // `_have_cram_md5_support` is false on this interpreter: the guard at
        // `smtplib.py:186-190` fails `hmac.digest(b'', b'', 'md5')` once the
        // `md5` module is gone, so `preferred_auths` is `PLAIN, LOGIN` (probe
        // T5 also confirms the sink offering only CRAM-MD5 gets
        // `No suitable authentication method found.`).
        let chosen: Vec<&str> = ["PLAIN", "LOGIN"]
            .into_iter()
            .filter(|mechanism| advertised.iter().any(|auth| auth == mechanism))
            .collect();
        if chosen.is_empty() {
            // `smtplib.py:724-725`, probe E6.
            return Err(SmtpError::NoAuthMethod);
        }
        let mut last: Option<SmtpError> = None;
        for mechanism in chosen {
            match self.auth(mechanism, user, secret) {
                Ok(reply) if reply.code == 235 || reply.code == 503 => return Ok(reply),
                Ok(reply) => {
                    // `smtplib.auth` raises for any other final code
                    // (`smtplib.py:668-670`), so this is that raise.
                    last = Some(SmtpError::Auth {
                        code: reply.code,
                        reply: reply.text,
                    });
                }
                Err(error @ SmtpError::Auth { .. }) => last = Some(error),
                Err(error) => return Err(error),
            }
        }
        // `smtplib.py:762-763`: the last mechanism's failure is the one raised.
        Err(last.unwrap_or(SmtpError::NoAuthMethod))
    }

    /// `smtplib.auth` (`smtplib.py:623-670`, read): PLAIN and LOGIN both answer
    /// with an initial response (RFC 4954), so the first command carries the
    /// credential and `auth_login` returns the user name before the challenge
    /// (`smtplib.py:687-694`). Probe T4 recorded both transcripts.
    fn auth(&mut self, mechanism: &str, user: &str, secret: &str) -> Result<SmtpReply, SmtpError> {
        let mechanism = mechanism.to_uppercase();
        let initial = if mechanism == "PLAIN" {
            format!("\0{user}\0{secret}")
        } else {
            user.to_string()
        };
        let mut reply = self.docmd(
            "AUTH",
            &format!("{mechanism} {}", STANDARD.encode(initial.as_bytes())),
        )?;
        // `_auth_challenge_count` starts at 1 because an initial response was
        // sent (`smtplib.py:651`).
        let mut challenges = 1u32;
        while reply.code == 334 {
            challenges += 1;
            let answer = if mechanism == "PLAIN" {
                // `auth_plain` ignores the challenge and returns the same
                // credential (`smtplib.py:683-686`).
                format!("\0{user}\0{secret}")
            } else {
                secret.to_string()
            };
            // The bare base64 line, no verb: `smtplib.py:660`.
            reply = self.docmd(&STANDARD.encode(answer.as_bytes()), "")?;
            if challenges > MAX_CHALLENGE {
                // `smtplib.py:662-665`, with `repr((code, resp))` as its tail.
                return Err(SmtpError::AuthLoop(format!(
                    "Server AUTH mechanism infinite loop. Last response: ({}, b'{}')",
                    reply.code, reply.text
                )));
            }
        }
        if reply.code == 235 || reply.code == 503 {
            return Ok(reply);
        }
        Err(SmtpError::Auth {
            code: reply.code,
            reply: reply.text,
        })
    }

    /// `smtplib.mail` (`smtplib.py:534-553`, read). The options list is only
    /// sent when the last EHLO answered 250 — that is the gate that decides
    /// whether `size=` appears (probe H1: `mail from:<me@example.com> size=256`).
    pub fn mail_from(&mut self, sender: &str, options: &[String]) -> Result<SmtpReply, SmtpError> {
        let mut optionlist = String::new();
        if !options.is_empty() && self.does_esmtp {
            optionlist = format!(" {}", options.join(" "));
        }
        self.putcmd("mail", &format!("from:{}{optionlist}", quoteaddr(sender)))?;
        self.read_reply()
    }

    /// `smtplib.rcpt` (`smtplib.py:555-561`, read).
    pub fn rcpt_to(&mut self, recipient: &str) -> Result<SmtpReply, SmtpError> {
        self.putcmd("rcpt", &format!("to:{}", quoteaddr(recipient)))?;
        self.read_reply()
    }

    /// `smtplib.data` (`smtplib.py:563-591`, read): 354 must answer `DATA`, the
    /// payload is dot-stuffed (`_quote_periods`, `smtplib.py:176-177`, which is
    /// `re.sub(r'(?m)^\\.', '..', …)` — a leading dot on any line, counted from
    /// a `\n`), a trailing CRLF is added if the payload lacks one, and the
    /// terminator is `.\r\n`. Probe T7.
    pub fn data(&mut self, message: &[u8]) -> Result<SmtpReply, SmtpError> {
        self.putcmd("data", "")?;
        let reply = self.read_reply()?;
        if reply.code != 354 {
            return Err(SmtpError::Data {
                code: reply.code,
                reply: reply.text,
            });
        }
        let mut payload = quote_periods(message);
        if payload.last() != Some(&b'\n') {
            payload.extend_from_slice(b"\r\n");
        }
        payload.extend_from_slice(b".\r\n");
        self.transport.write_all(&payload)?;
        self.read_reply()
    }

    /// `smtplib.rset` (`smtplib.py:516`), the reset v1 reaches only through
    /// `sendmail`'s failure paths (`smtplib.py:884,903,911`).
    pub fn rset(&mut self) -> Result<SmtpReply, SmtpError> {
        self.docmd("rset", "")
    }

    /// The shutdown v1 gets from its `with` block: `SMTP.__exit__`
    /// (`smtplib.py:286-293`, read) sends `QUIT`, raises
    /// `SMTPResponseException` on any reply but 221, ignores a server that has
    /// already hung up, and closes the socket either way. Probe T12.
    pub fn quit(&mut self) -> Result<(), SmtpError> {
        let outcome = self.docmd("QUIT", "");
        self.close();
        match outcome {
            Ok(reply) if reply.code == 221 => Ok(()),
            Ok(reply) => Err(SmtpError::Response {
                code: reply.code,
                reply: reply.text,
            }),
            Err(error @ SmtpError::Disconnected(_)) => {
                let _ = error;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

/// `smtplib`'s `local_hostname` argument (`smtplib.py:270`, `socket.getfqdn()`).
/// `std` has no hostname call, so this shells out to `hostname`, which on this
/// Mac gives `Mac-mini.local` while `getfqdn()` gave the reverse-DNS
/// placeholder probe G3 recorded (`1.0.0...ip6.arpa`). Divergence: the EHLO and
/// HELO argument differs in text. It is the name the server logs, not part of
/// any delivery decision.
fn localhost_name() -> String {
    match std::process::Command::new("hostname").output() {
        Ok(output) if output.status.success() => {
            let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if name.is_empty() {
                "127.0.0.1".to_string()
            } else {
                name
            }
        }
        _ => "127.0.0.1".to_string(),
    }
}

/// The `OLDSTYLE_AUTH` match of `smtplib.py:67` (`auth=(.*)`, case-insensitive)
/// anchored at the start of the line, as `re.match` anchors it.
fn oldstyle_auth(line: &str) -> Option<&str> {
    if line.len() < 5 || !line[..5].eq_ignore_ascii_case("auth=") {
        return None;
    }
    Some(&line[5..])
}

/// `email.utils.quoteaddr` (`email/utils.py`, read; probe G2): the angle-bracket
/// form of the address alone, a display name dropped, and a local part that
/// needs it quoted.
fn quoteaddr(address: &str) -> String {
    let address = address.trim();
    let (local, domain) = match address.split_once('@') {
        Some((local, domain)) => (local.trim(), domain.trim()),
        None => (address, ""),
    };
    let local = if local.starts_with('"')
        || !local
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '"' && c != '(' && c != ')')
    {
        format!("\"{}\"", local.replace('"', "\\\""))
    } else {
        local.to_string()
    };
    if domain.is_empty() {
        format!("<{local}>")
    } else {
        format!("<{local}@{domain}>")
    }
}

/// `_quote_periods` (`smtplib.py:176-177`): double a dot at the start of any
/// line, where a line starts at the beginning of the payload or after a `\n`.
fn quote_periods(payload: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(payload.len() + 8);
    let mut at_line_start = true;
    for byte in payload {
        if at_line_start && *byte == b'.' {
            out.push(b'.');
        }
        out.push(*byte);
        at_line_start = *byte == b'\n';
    }
    out
}

/// v1's error value: `{"error": str(exc)}` (`imap_handler.py:527`), and the
/// same shape for the credential load at `capability.py:545`.
pub fn smtp_error(error: &SmtpError) -> Value {
    serde_json::json!({"error": error.to_string()})
}

#[cfg(test)]
mod tests {
    use super::*;
}
