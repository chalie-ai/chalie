//! The mail capability — v1 `backend/capabilities/mail_capability/` (2,919 lines over
//! six modules, the largest package in the port and the reason wave 4 is staged:
//! providers + triage (219) → carddav + caldav (1,085) → imap_handler (569) →
//! capability.py (1,045), each gated and committed on its own.
//!
//! This stage is the part with no I/O in it: the address helpers, the provider table,
//! and triage. The IMAP, CalDAV and CardDAV handlers sit behind the seams in
//! [`super::ports`] (`ImapMail`, `MailTransport`, `CalendarStore`, `ContactSource`,
//! `EmailTriage`) and arrive with the packages that implement them.

mod caldav;
pub mod capability;
mod carddav;
mod connect;
pub mod dav;
mod email;
mod imap_session;
mod imap_wire;
mod lines;
mod mime_body;
mod mime_names;
mod providers;
mod smtp;
mod triage;
mod vcard;
mod vevent;
mod xml;

pub use caldav::Caldav;
pub use capability::{MailCapability, MailIngest, MailSeams, MailSender, SmtpCredentials, tools};
pub use carddav::CarddavContacts;
pub use connect::{CONNECT_TIMEOUT, VaultImap};
pub use email::Email;
pub use imap_session::{
    ActionFailure, DeleteMail, ImapHandler, MailAction, MarkImportant, MarkRead, MoveToSpam,
    OutgoingMessage, default_actions,
};
pub use imap_wire::{
    FETCH_BODYSTRUCTURE, FETCH_HEADER, FETCH_RFC822, FetchResult, FetchValue, Folder, ImapClient,
    ImapConnection, Mailbox, SEARCH_LIMIT, Search,
};
pub use lines::{Component, LineError, Property, Stream, read_calendar_stream, read_stream};
pub use mime_body::{
    Header, MailError, Part, attachment_meta, extract_attachments, extract_body, parse_headers,
    safe_filename,
};
pub use mime_names::{content_type_for, extension_for};
pub use providers::{
    CustomMail, ServerSettings, UnifiedProvider, discover_provider, list_supported_providers,
};
pub use smtp::{
    AsciiSafePolicy, DRIVER, LettreMail, SendPolicy, SmtpCreds, SmtpError, SmtpMailer,
    SmtpSettings, mailer_for, register,
};
pub use triage::{ACTIONABLE, AnchorTriage, INFORMATIONAL, NOISE, email_text};
pub use vcard::{TYPE_OTHER, VCard, parse_vcard, read_one};
pub use vevent::{EventError, VEvent, parse_event};
pub use xml::{Attribute, Node, XmlError, read_document};
