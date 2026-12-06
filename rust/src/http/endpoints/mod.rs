//! The 12 `Endpoint(slug)` controllers of v1's `backend/api/routes.py`.
//!
//! Each module answers the two rules `Endpoint.namespace()` generates:
//! `/api/{slug}/all` and `/api/{slug}/<string:id>`. v1 registers GET, POST, PUT
//! and DELETE on both and returns the enveloped 405 for every verb a controller
//! does not implement; `src/routes.rs` mounts the implemented ones and lets the
//! router answer 405 for the rest.

pub mod agents;
pub mod capabilities;
pub mod lists;
pub mod mcp_clients;
pub mod mcp_settings;
pub mod policies;
pub mod projects;
pub mod providers;
pub mod scheduler;
pub mod threads;
pub mod tool_calls;
pub mod wrappers;
