//! Services — the cross-cutting read interfaces the rest of the app goes
//! through instead of touching a store directly.
//!
//! v1 keeps these in `backend/app/services/`; v2 has no such directory because
//! everything else in this crate is a model, a tool, an ability, or a route.
//! These two are none of those: they are the single place a fact is read, which
//! is what v1's `locale_service.py` docstring demands and what decision D17
//! rules for the whole timezone surface.
//!
//! # The rule, from v1's own docstring (`services/locale_service.py:1-14`)
//!
//! - ALL dates/times stored in the database MUST pass through
//!   [`locale::Locale`] and be UTC.
//! - ALL dates/times shown to a user or used in a trigger MUST pass through it
//!   and be converted to the user's local timezone — the one the telemetry
//!   heartbeat carried.
//! - ALL locale-sensitive values (timezone, locale, language, currency,
//!   location) MUST be read from it — never directly from telemetry, settings,
//!   or env.
//!
//! So: `client_context` owns the snapshot and its stores; `locale` is the only
//! reader of it. Nothing outside this directory may read
//! [`client_context::Telemetry`], and nothing outside it may decide which
//! timezone a rendering uses. Routes, tools, models and prompts ask
//! [`locale::AppLocale`] (or hold an `Arc<dyn locale::Locale>`).
//!
//! D17, in Dylan's words: "Database data is always translated to UTC, but the
//! agent and the user should always see all dates and time in the user's
//! current timezone based on what is picked up by the telemetry endpoint."
//! UTC is the fallback only until the first heartbeat arrives.

pub mod bridge;
pub mod client_context;
pub mod contact_index;
pub mod credentials;
pub mod graph_store;
pub mod http;
pub mod locale;
pub mod manifests;

pub use bridge::{BridgeError, calls_in_flight};
pub use client_context::{ClientContext, ClientContextService, Heartbeat, Snapshot, Telemetry};
pub use contact_index::ContactService;
pub use credentials::SqlCredentialStore;
pub use locale::{AppLocale, Locale, LocaleFields};
