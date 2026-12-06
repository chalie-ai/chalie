//! The 39 `Action(slug, verb)` controllers of v1's `backend/api/routes.py`.
//!
//! Each `Action` generates two rules — `/api/{slug}/{verb}` and
//! `/api/{slug}/{verb}/<id>` — and v1 dispatches the first by passing the create
//! sentinel id `"-1"` (`action.py:VerbResource`). One Rust pattern covers both:
//! `/api/{slug}/{verb}/{id?}` with `Params(Option<String>)`, where `None` is
//! exactly v1's `"-1"`.
//!
//! v1 registers GET, POST, PUT and DELETE on every one of those rules and
//! answers its enveloped 405 for the verbs a controller does not implement — PUT
//! is never implemented on any action. Only the implemented verbs are mounted
//! here; the router answers 405 for the rest.

pub mod asks;
pub mod browser;
pub mod capabilities;
pub mod files;
pub mod lists;
pub mod mcp_clients;
pub mod memory;
pub mod policies;
pub mod providers;
pub mod scheduler;
pub mod settings;
pub mod snapshot;
pub mod threads;
pub mod voice;
