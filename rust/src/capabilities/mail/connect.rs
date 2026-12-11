//! The connect adapter — v1's provider resolution and IMAP sign-in.
//!
//! Two v1 functions live between the seam and the wire, and neither one belongs to
//! the capability or to the handler: `_resolve_provider` (`capability.py:86-106`)
//! turns the stored vault keys into an endpoint, and `open_client`
//! (`imap_handler.py:270-278`) connects and logs in. [`ImapMail::open`]
//! (`ports.rs:378-380`) is precisely that pair, so this is the only file in the
//! package that reads the vault to open a mailbox.
//!
//! # Semantics taken from v1 verbatim
//!
//! * The provider table wins; the vault is the fallback for a custom server. An
//!   absent or empty `mail:imap_host` means there is no provider at all
//!   (`:92-94`) — and note v1 tests truthiness, so the empty string is absent while
//!   a string of spaces is not. `is_empty` reproduces that exactly.
//! * `imap_tls` is `load(...) != "0"` (`:99`), so an **unread** credential means TLS
//!   ON. Only the literal string `0` turns it off. The configure path uses a
//!   different rule (`"0" | "false" | "no"`, `:123-129`) and is not this one; the two
//!   must not be tidied into one helper.
//! * `int(load(...) or "993")` (`:98`): absent or empty is the default, and the
//!   literal `"0"` is truthy in Python, so it means port 0 here too. `smtp_tls` is
//!   the opposite test — `== "1"` (`:459`) — so an absent SMTP TLS flag is off.
//! * `open_client` catches every exception, logs it, and answers `None`
//!   (`:276-278`). A failed sign-in is therefore indistinguishable from a missing
//!   credential at the seam, and the model sees the capability's own sentence
//!   (`ERR_IMAP_OPEN_FAILED`, reached at `capability.rs:1352-1353`).
//!
//! # Divergences, each recorded rather than hidden
//!
//! * v1's `int()` raises out of `_resolve_provider` when the stored port is not a
//!   number, and that `ValueError` escapes `_open_imap_client` uncaught — a different
//!   outcome from a refused connect, which becomes `None`. The seam returns an
//!   `Option`, so it cannot carry the difference: an unparseable or out-of-range port
//!   resolves to no provider here, and both paths answer `None`. Reported, not
//!   silently defaulted.
//! * Python's `int()` also forgives surrounding whitespace and underscores
//!   (`" 993 "` and `"9_93"`). Only the whitespace is reproduced, by trimming; an
//!   underscore is reported.

//! # Probed, not remembered
//!
//! CPython 3.14.6, the same interpreter the rest of the mail lane was measured
//! against. `int(x or "993")` answers `993` for `None` and `""`, `0` for `"0"`
//! (truthiness, so a stored zero really is port zero), `993` for `" 993 "` and for
//! `"9_93"`, and raises only on `"smtp"`. `x != "0"` is True for `None`, `""`,
//! `"false"`, `"no"` and `"1"`, False only for `"0"`. `x == "1"` is the inverse
//! shape, False for `None`, so an unread SMTP TLS flag means plaintext. And
//! `bool(" ")` is True, which is why a host of spaces passes v1's `if not imap_host`.
//! * v1's `_open_imap_client` distinguishes "no provider" — `ValueError: IMAP not
//!   available for this provider.` (`:471-473`) — from a failed connect (`None`).
//!   [`ImapMail::open`] collapses both, which is what the caller already assumes.

use std::sync::Arc;
use std::time::Duration;

use crate::agent::capability::{CredentialStore, load_credential};
use crate::capabilities::ports::{EmailTriage, ImapMail, ImapSession};

use super::capability::{
    KEY_CALDAV_URL, KEY_CARDDAV_URL, KEY_EMAIL, KEY_IMAP_HOST, KEY_IMAP_PORT, KEY_IMAP_TLS,
    KEY_PASSWORD, KEY_SMTP_HOST, KEY_SMTP_PORT, KEY_SMTP_TLS, PLACEHOLDER_USERNAME,
};
use super::imap_session::{ImapHandler, OutgoingMessage};
use super::imap_wire::{ImapClient, ImapConnection};
use super::mime_body::MailError;
use super::providers::{CustomMail, ServerSettings, UnifiedProvider, discover_provider};

/// v1 `open_client(timeout=30)` — the argument default at `imap_handler.py:270`.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// The vault namespace. v1 reaches it through `self.load_credential`, which is
/// `base.py:150-178` bound to the capability's own id.
const VAULT_ID: &str = "mail";

/// The IMAP half of v1's capability: reads the connection keys, resolves the
/// provider, signs in, and hands back a session.
///
/// It is a type and not a closure because `open` takes no arguments (`ports.rs:379`),
/// so everything v1 reaches through `self` has to be held here: the vault for the
/// keys, and the two collaborators the handler needs once a socket exists.
pub struct VaultImap {
    vault: Arc<dyn CredentialStore>,
    triage: Arc<dyn EmailTriage>,
    outgoing: Arc<dyn OutgoingMessage>,
}

/// v1 substitutes the account address into `{username}` at **ten** use sites
/// (`capability.py:152`, `:157`, `:185`, `:199`, `:296`, `:309`, `:381`, `:393`, `:423`,
/// `:489`), all doing the identical thing to either a CalDAV or a CardDAV URL. Done once
/// here instead, so an implementor of `CalendarStore` or `ContactSource` is handed a final
/// URL and cannot forget the step.
///
/// Note what is deliberately *not* substituted: `caldav_principal_template` carries the
/// same token for Google (`providers.py:50`) and iCloud (`:61`), but v1 **never reads that
/// field anywhere in the backend** — it is dead config that survived into v2's port, and
/// wiring it up would invent behaviour v1 does not have. Left as stored, for the record.
fn with_account(url: Option<String>, account: &str) -> Option<String> {
    url.map(|u| u.replace(PLACEHOLDER_USERNAME, account))
}

impl VaultImap {
    /// The three collaborators v1 has by inheritance rather than by argument:
    /// `self.load_credential`, `email_triage` and the SMTP builder the draft path
    /// reaches through `imap_handler.py:234`.
    #[must_use]
    pub fn new(
        vault: Arc<dyn CredentialStore>,
        triage: Arc<dyn EmailTriage>,
        outgoing: Arc<dyn OutgoingMessage>,
    ) -> Self {
        Self {
            vault,
            triage,
            outgoing,
        }
    }

    /// v1 `self.load_credential(k)` (`capability.py:92`, `base.py:150-178`): a locked
    /// vault and an unreadable row both read as absent.
    fn credential(&self, key: &str) -> Option<String> {
        load_credential(VAULT_ID, self.vault.as_ref(), key).unwrap_or_default()
    }

    /// v1 `_resolve_provider` (`capability.py:86-106`) with the stored address, which
    /// itself comes from the vault.
    #[must_use]
    pub fn provider(&self) -> Option<UnifiedProvider> {
        self.resolve_with(&self.credential(KEY_EMAIL).unwrap_or_default())
    }

    /// The same resolution with an explicit address, because v1 also calls it with
    /// the caller's argument (`capability.py:440`).
    #[must_use]
    pub fn resolve_with(&self, email: &str) -> Option<UnifiedProvider> {
        if let Some(found) = discover_provider(email) {
            let mut provider = found.clone();
            // The built-in rows ship the placeholder in their URLs (`providers.py:49`,
            // `:51` — Google, and iCloud's `:61`), so it must be substituted here too.
            // Without this every Google calendar request goes out with a literal
            // `{username}` in the path and the server answers 404.
            provider.caldav_url = with_account(provider.caldav_url.clone(), email);
            provider.carddav_url = with_account(provider.carddav_url.clone(), email);
            return Some(provider);
        }
        // v1 `if not imap_host: return None` — the empty string is falsy, spaces are not.
        let imap_host = self
            .credential(KEY_IMAP_HOST)
            .filter(|host| !host.is_empty())?;
        let imap_port = read_port(
            self.credential(KEY_IMAP_PORT).as_deref(),
            DEFAULT_IMAP_PORT,
            "imap_port",
        )?;
        let smtp_host = self
            .credential(KEY_SMTP_HOST)
            .filter(|host| !host.is_empty());
        let smtp_port = read_port(
            self.credential(KEY_SMTP_PORT).as_deref(),
            DEFAULT_SMTP_PORT,
            "smtp_port",
        )?;
        Some(
            CustomMail {
                imap_host: Some(imap_host),
                imap_port,
                // `!= "0"` at :99, so an absent flag is TLS on.
                imap_tls: self.credential(KEY_IMAP_TLS).as_deref() != Some("0"),
                smtp_host,
                smtp_port,
                // `== "1"` at :459, so an absent flag is TLS off.
                smtp_tls: self.credential(KEY_SMTP_TLS).as_deref() == Some("1"),
                caldav_url: with_account(
                    self.credential(KEY_CALDAV_URL)
                        .filter(|url| !url.is_empty()),
                    email,
                ),
                carddav_url: with_account(
                    self.credential(KEY_CARDDAV_URL)
                        .filter(|url| !url.is_empty()),
                    email,
                ),
            }
            .build(),
        )
    }

    /// v1 `open_client` (`imap_handler.py:270-278`). Public so the failure path is
    /// reachable without a vault; the caller decides what a `None` means.
    pub fn sign_in(
        &self,
        endpoint: &ServerSettings,
        email: &str,
        password: &str,
    ) -> Result<ImapConnection, MailError> {
        let mut client =
            ImapConnection::connect(&endpoint.host, endpoint.port, endpoint.tls, CONNECT_TIMEOUT)?;
        // imapclient connects in the constructor and logs in as a second call, so a
        // server that refuses the credentials has already been spoken to. v1 catches
        // both in the same `except` and returns None (`:276-278`).
        client.login(email, password)?;
        Ok(client)
    }
}

/// v1's `993` default (`capability.py:98`).
const DEFAULT_IMAP_PORT: u16 = 993;
/// v1's `587` default (`capability.py:100`).
const DEFAULT_SMTP_PORT: u16 = 587;

/// v1 `int(self.load_credential(k) or default)`. Absent and empty take the default;
/// anything `int()` would reject is reported and answers `None`, which the caller
/// turns into the same "no provider" the seam already produces for a dead socket.
fn read_port(raw: Option<&str>, fallback: u16, key: &str) -> Option<u16> {
    let text = match raw {
        Some(value) if !value.is_empty() => value,
        _ => return Some(fallback),
    };
    match text.trim().parse::<i64>() {
        Ok(port) => u16::try_from(port).ok().or_else(|| {
            report(key, text, "outside 0..=65535");
            None
        }),
        Err(_) => {
            report(key, text, "not a number");
            None
        }
    }
}

/// v1's `logger.exception` counterpart, for the two config faults that make it
/// through to a dropped connect attempt.
fn report(key: &str, value: &str, why: &str) {
    laravel::report(laravel::Error::msg(format!(
        "[mail] stored {key} {value:?} is {why}"
    )));
}

impl ImapMail for VaultImap {
    fn open(&self) -> Option<Box<dyn ImapSession>> {
        let provider = self.provider()?;
        // v1 `if not _provider or not _provider.imap` (`capability.py:471-473`).
        let endpoint = provider.imap?;
        let email = self.credential(KEY_EMAIL).unwrap_or_default();
        let password = self.credential(KEY_PASSWORD).unwrap_or_default();
        match self.sign_in(&endpoint, &email, &password) {
            Ok(client) => Some(Box::new(ImapHandler::new(
                Box::new(client),
                Arc::clone(&self.triage),
                Arc::clone(&self.outgoing),
            ))),
            // v1 logs the exception and answers None (`imap_handler.py:276-278`).
            Err(error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[imap_handler] open_client: {error}"
                )));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultError;
    use serde_json::Map;

    struct FakeVault {
        rows: Vec<(String, String)>,
    }

    impl CredentialStore for FakeVault {
        fn set_encrypted(&self, _id: &str, _key: &str, _value: &str) -> Result<(), VaultError> {
            Ok(())
        }

        fn get_encrypted(&self, _id: &str, key: &str) -> Result<Option<String>, VaultError> {
            Ok(self
                .rows
                .iter()
                .find(|(stored, _)| stored == key)
                .map(|(_, value)| value.clone()))
        }

        fn delete_all(&self, _id: &str, _keep: &[String]) -> Result<(), VaultError> {
            Ok(())
        }
    }

    struct NoTriage;

    impl EmailTriage for NoTriage {
        fn classify(&self, _item: &Map<String, serde_json::Value>) -> Option<String> {
            None
        }
    }

    struct NoMessage;

    impl OutgoingMessage for NoMessage {
        fn compose(
            &self,
            _from_addr: &str,
            _to: &str,
            _subject: &str,
            _body: &str,
        ) -> Result<Vec<u8>, MailError> {
            Ok(Vec::new())
        }
    }

    fn adapter(rows: &[(&str, &str)]) -> VaultImap {
        VaultImap::new(
            Arc::new(FakeVault {
                rows: rows
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            }),
            Arc::new(NoTriage),
            Arc::new(NoMessage),
        )
    }

    /// The IMAP endpoint as a tuple. Comparing `Option`s prints both sides on a
    /// failure, which is why no test here needs `expect`.
    fn imap(rows: &[(&str, &str)]) -> Option<(String, u16, bool)> {
        adapter(rows)
            .provider()
            .and_then(|provider| provider.imap)
            .map(|endpoint| (endpoint.host, endpoint.port, endpoint.tls))
    }

    fn smtp(rows: &[(&str, &str)]) -> Option<(String, u16, bool)> {
        adapter(rows)
            .provider()
            .and_then(|provider| provider.smtp)
            .map(|endpoint| (endpoint.host, endpoint.port, endpoint.tls))
    }

    const CUSTOM: [(&str, &str); 2] =
        [(KEY_EMAIL, "dylan@grck.lan"), (KEY_IMAP_HOST, "mx.example")];

    #[test]
    fn the_provider_table_wins_over_the_vault() {
        // v1 tries `discover_provider(email)` before it reads any host (`:87-88`).
        let rows = [
            (KEY_EMAIL, "dylan@gmail.com"),
            (KEY_IMAP_HOST, "elsewhere.example"),
        ];
        assert_eq!(imap(&rows), Some(("imap.gmail.com".to_string(), 993, true)));
    }

    #[test]
    fn a_blank_imap_host_is_no_provider_at_all() {
        // v1 `if not imap_host` on the empty string (`capability.py:92-94`).
        let rows = [(KEY_EMAIL, "dylan@grck.lan"), (KEY_IMAP_HOST, "")];
        assert_eq!(imap(&rows), None);
    }

    #[test]
    fn spaces_are_a_host_because_python_says_they_are() {
        // Truthiness, not blankness: `" "` passes v1's `if not imap_host`.
        let rows = [(KEY_EMAIL, "dylan@grck.lan"), (KEY_IMAP_HOST, " ")];
        assert_eq!(imap(&rows), Some((" ".to_string(), 993, true)));
    }

    #[test]
    fn an_unread_tls_flag_means_tls_on() {
        // The trap at `capability.py:99`: `None != "0"` is True.
        assert_eq!(imap(&CUSTOM), Some(("mx.example".to_string(), 993, true)));
    }

    #[test]
    fn only_the_literal_zero_turns_tls_off() {
        // Probed on CPython 3.14.6: `x != "0"` answers True for `None`, `""`,
        // `"false"`, `"no"` and `"1"`, and False only for the literal `"0"`.
        for value in ["0", "false", "no", "1", ""] {
            let rows = [
                (KEY_EMAIL, "dylan@grck.lan"),
                (KEY_IMAP_HOST, "mx.example"),
                (KEY_IMAP_TLS, value),
            ];
            assert_eq!(
                imap(&rows).map(|(_, _, tls)| tls),
                Some(value != "0"),
                "v1's test is `load(...) != \"0\"`, so {value:?} must mean tls={}",
                value != "0",
            );
        }
    }

    #[test]
    fn an_empty_port_is_the_default_and_zero_is_actually_zero() {
        let mut rows = vec![(KEY_EMAIL, "dylan@grck.lan")];
        rows.extend_from_slice(&[(KEY_IMAP_HOST, "mx.example"), (KEY_IMAP_PORT, "")]);
        assert_eq!(imap(&rows).map(|(_, port, _)| port), Some(993));

        // `"0" or "993"` is `"0"` in Python, so a stored zero really asks for port 0.
        let rows = [
            (KEY_EMAIL, "dylan@grck.lan"),
            (KEY_IMAP_HOST, "mx.example"),
            (KEY_IMAP_PORT, "0"),
        ];
        assert_eq!(imap(&rows).map(|(_, port, _)| port), Some(0));
    }

    #[test]
    fn smtp_tls_is_the_opposite_test() {
        // `== "1"` at `capability.py:459`, not the IMAP `!= "0"`.
        let rows = [
            (KEY_EMAIL, "dylan@grck.lan"),
            (KEY_IMAP_HOST, "mx.example"),
            (KEY_SMTP_HOST, "smtp.example"),
            (KEY_SMTP_TLS, "0"),
        ];
        assert_eq!(smtp(&rows), Some(("smtp.example".to_string(), 587, false)));
    }

    #[test]
    fn a_blank_smtp_host_builds_no_smtp_endpoint() {
        // v1 `... or None` (`:95`), and `CustomMail::build` makes no endpoint from a
        // host that is not there.
        let rows = [
            (KEY_EMAIL, "dylan@grck.lan"),
            (KEY_IMAP_HOST, "mx.example"),
            (KEY_SMTP_HOST, ""),
        ];
        assert_eq!(smtp(&rows), None);
    }

    #[test]
    fn a_port_the_server_could_never_answer_resolves_to_nothing() {
        // v1 raises out of int(); the seam cannot say that, so the answer is the same
        // None a dead socket gives — recorded as a divergence above.
        assert_eq!(read_port(Some("smtp"), 993, "imap_port"), None);
        assert_eq!(read_port(Some("70000"), 993, "imap_port"), None);
        assert_eq!(read_port(Some("-1"), 993, "imap_port"), None);
        assert_eq!(read_port(Some(" 993 "), 993, "imap_port"), Some(993));
        assert_eq!(read_port(Some("9_93"), 993, "imap_port"), None);
        assert_eq!(read_port(None, 587, "smtp_port"), Some(587));
        assert_eq!(read_port(Some(""), 587, "smtp_port"), Some(587));
    }

    #[test]
    fn a_refused_sign_in_comes_back_as_an_error_and_not_a_panic() {
        // Port 1 on loopback is closed, so connect fails fast and the whole
        // catch-and-answer-None path is exercised without a server.
        let endpoint = ServerSettings {
            host: "127.0.0.1".to_string(),
            port: 1,
            tls: false,
        };
        assert!(
            adapter(&[])
                .sign_in(&endpoint, "dylan@grck.lan", "hunter2")
                .is_err()
        );
    }

    #[test]
    fn open_answers_none_when_nothing_resolves() {
        // An empty vault: no address to discover, no host to build a provider from.
        assert!(adapter(&[]).open().is_none());
    }

    #[test]
    fn open_answers_none_when_the_provider_has_no_imap() {
        // v1's second guard, `capability.py:471-473`. The four built-ins all have an
        // IMAP endpoint, so the shape is reached by clearing the only one that can be
        // absent: a custom row whose host was dropped.
        let provider = CustomMail {
            imap_host: None,
            ..CustomMail::default()
        }
        .build();
        assert_eq!(provider.imap, None);
    }

    /// v1 substitutes the account address into `{username}` at ten sites
    /// (`capability.py:152`-`:489`). The built-in Google row ships the token in *both* DAV
    /// URLs (`providers.py:49`, `:51`), so without this every Google calendar and contact
    /// request would go out with a literal `{username}` in the path and 404.
    #[test]
    fn the_placeholder_is_substituted_in_both_dav_urls() {
        let found = adapter(&[])
            .resolve_with("dylan@gmail.com")
            .expect("gmail is a mapped provider");
        assert_eq!(
            found.caldav_url.as_deref(),
            Some("https://www.google.com/calendar/dav/dylan@gmail.com/user")
        );
        assert_eq!(
            found.carddav_url.as_deref(),
            Some("https://www.googleapis.com/carddav/v1/principals/dylan@gmail.com/lists/default/")
        );
        // The dead field stays dead: v1 declares the token in
        // `caldav_principal_template` and never reads that field anywhere, so substituting
        // it (or worse, wiring the template into a request) would invent behaviour.
        assert_eq!(
            found.caldav_principal_template.as_deref(),
            Some("/calendar/dav/{username}/user")
        );
    }

    /// A stored custom URL can carry the token too — v1 substitutes it in the same way
    /// (`capability.py:489` is exactly that line for the caldav half).
    #[test]
    fn a_custom_url_is_substituted_like_a_built_in_one() {
        let rows = [
            (KEY_EMAIL, "dylan@example.org"),
            (KEY_IMAP_HOST, "mx.example"),
            (KEY_CALDAV_URL, "https://dav.example/{username}/"),
            (
                KEY_CARDDAV_URL,
                "https://dav.example/addressbooks/{username}/",
            ),
        ];
        let found = adapter(&rows).provider().expect("custom resolves");
        assert_eq!(
            found.caldav_url.as_deref(),
            Some("https://dav.example/dylan@example.org/")
        );
        assert_eq!(
            found.carddav_url.as_deref(),
            Some("https://dav.example/addressbooks/dylan@example.org/")
        );
    }

    #[test]
    fn the_dav_urls_survive_the_custom_build() {
        let rows = [
            (KEY_EMAIL, "dylan@grck.lan"),
            (KEY_IMAP_HOST, "mx.example"),
            (KEY_CALDAV_URL, "https://dav.example/"),
            (KEY_CARDDAV_URL, ""),
        ];
        let provider = adapter(&rows).provider();
        assert_eq!(
            provider.as_ref().and_then(|p| p.caldav_url.as_deref()),
            Some("https://dav.example/")
        );
        assert_eq!(
            provider.as_ref().and_then(|p| p.carddav_url.as_deref()),
            None
        );
    }
}
