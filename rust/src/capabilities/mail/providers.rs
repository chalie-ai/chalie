//! The mail provider registry — v1 `mail_capability/providers.py` (145): four built-in
//! providers, the domain map that selects one from an address, and the custom-provider
//! builder. It is data, not dispatch: everything downstream (IMAP, SMTP, CalDAV,
//! CardDAV) reads its endpoint off the row rather than branching on a provider name.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use super::email::Email;

/// v1 `ServerSettings` (`providers.py:12-17`): one host/port/TLS triple, used for both
/// the IMAP and the SMTP endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSettings {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}

/// v1 `UnifiedProvider` (`providers.py:21-39`). A `None` endpoint means the provider
/// has no such service at all — v1's comment (`:24-25`) notes all four built-ins do
/// have IMAP; the `None`s are all CalDAV/CardDAV, plus the absent hosts a custom
/// provider may leave out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedProvider {
    pub name: String,
    pub imap: Option<ServerSettings>,
    pub smtp: Option<ServerSettings>,
    /// The CalDAV root. v1 substitutes `{username}` in `caldav_handler.py`, so the
    /// placeholder is kept verbatim here.
    pub caldav_url: Option<String>,
    /// v1 `caldav_principal_template` (`:29`): the principal path, `None` where the
    /// provider needs a PROPFIND to find it.
    pub caldav_principal_template: Option<String>,
    pub carddav_url: Option<String>,
    pub requires_app_password: bool,
    /// v1 `notes` (`:38-39`): the setup line shown during onboarding.
    pub notes: String,
}

/// v1 `_GOOGLE` (`providers.py:46-56`).
fn google() -> UnifiedProvider {
    UnifiedProvider {
        name: "Google".to_string(),
        imap: Some(ServerSettings {
            host: "imap.gmail.com".to_string(),
            port: 993,
            tls: true,
        }),
        smtp: Some(ServerSettings {
            host: "smtp.gmail.com".to_string(),
            port: 465,
            tls: true,
        }),
        caldav_url: Some("https://www.google.com/calendar/dav/{username}/user".to_string()),
        caldav_principal_template: Some("/calendar/dav/{username}/user".to_string()),
        carddav_url: Some(
            "https://www.googleapis.com/carddav/v1/principals/{username}/lists/default/"
                .to_string(),
        ),
        requires_app_password: true,
        notes: "Enable 2FA then create an App Password at myaccount.google.com/apppasswords"
            .to_string(),
    }
}

/// v1 `_APPLE` (`providers.py:58-66`) — the only built-in on submission port 587 with
/// TLS off, i.e. a STARTTLS upgrade rather than implicit TLS.
fn apple() -> UnifiedProvider {
    UnifiedProvider {
        name: "Apple".to_string(),
        imap: Some(ServerSettings {
            host: "imap.mail.me.com".to_string(),
            port: 993,
            tls: true,
        }),
        smtp: Some(ServerSettings {
            host: "smtp.mail.me.com".to_string(),
            port: 587,
            tls: false,
        }),
        caldav_url: Some("https://caldav.icloud.com/".to_string()),
        caldav_principal_template: Some("/{username}/principal/".to_string()),
        carddav_url: Some("https://contacts.icloud.com/".to_string()),
        requires_app_password: true,
        notes: "Generate an app-specific password at appleid.apple.com".to_string(),
    }
}

/// v1 `_YAHOO` (`providers.py:68-76`) — calendar yes, contacts no (v1's comment at
/// `:73`: Yahoo deprecated CardDAV).
fn yahoo() -> UnifiedProvider {
    UnifiedProvider {
        name: "Yahoo".to_string(),
        imap: Some(ServerSettings {
            host: "imap.mail.yahoo.com".to_string(),
            port: 993,
            tls: true,
        }),
        smtp: Some(ServerSettings {
            host: "smtp.mail.yahoo.com".to_string(),
            port: 465,
            tls: true,
        }),
        caldav_url: Some("https://caldav.calendar.yahoo.com/".to_string()),
        caldav_principal_template: None,
        carddav_url: None,
        requires_app_password: true,
        notes: "Generate an App Password at login.yahoo.com > Account Security".to_string(),
    }
}

/// v1 `_OUTLOOK` (`providers.py:78-86`) — mail only: v1's comments (`:81`, `:83`) note
/// Microsoft wants Graph API + OAuth, and has no CardDAV.
fn outlook() -> UnifiedProvider {
    UnifiedProvider {
        name: "Outlook".to_string(),
        imap: Some(ServerSettings {
            host: "outlook.office365.com".to_string(),
            port: 993,
            tls: true,
        }),
        smtp: Some(ServerSettings {
            host: "smtp.office365.com".to_string(),
            port: 587,
            tls: false,
        }),
        caldav_url: None,
        caldav_principal_template: None,
        carddav_url: None,
        requires_app_password: true,
        notes: "Enable 2FA then create an App Password in Microsoft account security".to_string(),
    }
}

/// v1 `PROVIDERS` (`providers.py:92-103`): ten domains onto the four providers. Built
/// once per process; the map is read-only from then on.
fn table() -> &'static HashMap<&'static str, UnifiedProvider> {
    static TABLE: OnceLock<HashMap<&'static str, UnifiedProvider>> = OnceLock::new();
    TABLE.get_or_init(|| {
        [
            ("gmail.com", google()),
            ("googlemail.com", google()),
            ("icloud.com", apple()),
            ("me.com", apple()),
            ("mac.com", apple()),
            ("yahoo.com", yahoo()),
            ("yahoo.co.uk", yahoo()),
            ("outlook.com", outlook()),
            ("hotmail.com", outlook()),
            ("live.com", outlook()),
        ]
        .into_iter()
        .collect()
    })
}

/// v1 `discover_provider` (`providers.py:110-116`): an address in, a provider row out.
/// The `@` test comes first because `Email.domain` echoes an address with no `@`.
#[must_use]
pub fn discover_provider(email: &str) -> Option<&'static UnifiedProvider> {
    if email.is_empty() || !email.contains('@') {
        return None;
    }
    let domain = Email::domain(email);
    if domain.is_empty() {
        return None;
    }
    table().get(domain.as_str())
}

/// v1 `list_supported_providers` (`providers.py:119-120`): the distinct names, sorted.
#[must_use]
pub fn list_supported_providers() -> Vec<String> {
    table()
        .values()
        .map(|provider| provider.name.clone())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

/// The keyword arguments of v1 `build_custom_provider` (`providers.py:123-132`). v1's
/// defaults are kept here rather than at each call site: `993` with TLS on for IMAP,
/// `587` with TLS off for SMTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomMail {
    pub imap_host: Option<String>,
    pub imap_port: u16,
    pub imap_tls: bool,
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_tls: bool,
    pub caldav_url: Option<String>,
    pub carddav_url: Option<String>,
}

impl Default for CustomMail {
    fn default() -> Self {
        Self {
            imap_host: None,
            imap_port: 993,
            imap_tls: true,
            smtp_host: None,
            smtp_port: 587,
            smtp_tls: false,
            caldav_url: None,
            carddav_url: None,
        }
    }
}

impl CustomMail {
    /// v1 `build_custom_provider` (`:133-145`): a host present makes an endpoint, a
    /// host absent makes none — the port and TLS flags are ignored in that case. A
    /// custom provider has no principal template and never needs an app password.
    #[must_use]
    pub fn build(&self) -> UnifiedProvider {
        UnifiedProvider {
            name: "Custom".to_string(),
            imap: self.imap_host.as_ref().map(|host| ServerSettings {
                host: host.clone(),
                port: self.imap_port,
                tls: self.imap_tls,
            }),
            smtp: self.smtp_host.as_ref().map(|host| ServerSettings {
                host: host.clone(),
                port: self.smtp_port,
                tls: self.smtp_tls,
            }),
            caldav_url: self.caldav_url.clone(),
            caldav_principal_template: None,
            carddav_url: self.carddav_url.clone(),
            requires_app_password: false,
            notes: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mapped_domain_reaches_its_provider() {
        let cases = [
            ("dylan@gmail.com", "Google"),
            ("dylan@googlemail.com", "Google"),
            ("dylan@icloud.com", "Apple"),
            ("dylan@me.com", "Apple"),
            ("dylan@mac.com", "Apple"),
            ("dylan@yahoo.com", "Yahoo"),
            ("dylan@yahoo.co.uk", "Yahoo"),
            ("dylan@outlook.com", "Outlook"),
            ("dylan@hotmail.com", "Outlook"),
            ("dylan@live.com", "Outlook"),
        ];
        for (address, name) in cases {
            let found = discover_provider(address).unwrap_or_else(|| panic!("{address} unmapped"));
            assert_eq!(found.name, name);
        }
    }

    #[test]
    fn the_domain_is_matched_case_insensitively_and_ignores_the_local_part() {
        assert_eq!(
            discover_provider("D.Y-Lan@ICLOUD.COM").map(|provider| provider.name.as_str()),
            Some("Apple")
        );
    }

    #[test]
    fn an_unmapped_or_malformed_address_has_no_provider() {
        assert!(discover_provider("dylan@grck.lan").is_none());
        assert!(discover_provider("dylan").is_none());
        assert!(discover_provider("").is_none());
        assert!(discover_provider("dylan@").is_none());
    }

    #[test]
    fn the_four_services_a_provider_may_lack() {
        let outlook = discover_provider("x@outlook.com").expect("outlook mapped");
        assert!(outlook.caldav_url.is_none());
        assert!(outlook.carddav_url.is_none());
        assert!(outlook.imap.is_some());

        let yahoo = discover_provider("x@yahoo.com").expect("yahoo mapped");
        assert!(yahoo.caldav_url.is_some());
        assert!(yahoo.caldav_principal_template.is_none());
        assert!(yahoo.carddav_url.is_none());

        let apple = discover_provider("x@icloud.com").expect("apple mapped");
        let apple_smtp = apple.smtp.clone().expect("apple has smtp");
        assert_eq!(apple_smtp.port, 587);
        assert!(!apple_smtp.tls);

        let google = discover_provider("x@gmail.com").expect("google mapped");
        let google_smtp = google.smtp.clone().expect("google has smtp");
        assert_eq!(google_smtp.port, 465);
        assert!(google_smtp.tls);
        assert_eq!(
            google.caldav_principal_template.as_deref(),
            Some("/calendar/dav/{username}/user")
        );
    }

    #[test]
    fn the_names_are_distinct_and_sorted() {
        assert_eq!(
            list_supported_providers(),
            ["Apple", "Google", "Outlook", "Yahoo"]
        );
    }

    #[test]
    fn a_custom_provider_keeps_v1s_port_defaults() {
        let custom = CustomMail::default();
        assert_eq!(custom.imap_port, 993);
        assert!(custom.imap_tls);
        assert_eq!(custom.smtp_port, 587);
        assert!(!custom.smtp_tls);
        assert!(!custom.build().requires_app_password);
        assert!(custom.build().imap.is_none());
        assert!(custom.build().caldav_principal_template.is_none());
    }

    #[test]
    fn a_custom_host_makes_an_endpoint_and_the_flags_travel_with_it() {
        let custom = CustomMail {
            imap_host: Some("mail.example.org".to_string()),
            smtp_host: Some("smtp.example.org".to_string()),
            smtp_tls: true,
            caldav_url: Some("https://caldav.example.org/".to_string()),
            ..CustomMail::default()
        }
        .build();
        assert_eq!(
            custom.imap,
            Some(ServerSettings {
                host: "mail.example.org".to_string(),
                port: 993,
                tls: true,
            })
        );
        assert_eq!(
            custom.smtp.as_ref().map(|smtp| (smtp.port, smtp.tls)),
            Some((587, true))
        );
        assert_eq!(custom.name, "Custom");
        assert!(custom.notes.is_empty());
    }
}
