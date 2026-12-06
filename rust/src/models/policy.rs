//! `policy` — the permission state machine (`backend/schema.sql:793`).
//!
//! `setting` is the one column in the eight whose TEXT is a closed set enforced by the
//! database: `CHECK (setting IN ('internal', 'allow', 'ask', 'deny'))`. The framework's
//! `#[derive(Enum)]` ports that closed set to a Rust type: each variant is stored
//! under its Serde name, so `#[serde(rename_all = "snake_case")]` makes the stored
//! strings exactly the four in the CHECK. Nothing can write a fifth value — the
//! attempt does not compile — and a row read back is a variant, not a string to match
//! on later. v1's `PolicyManager` kept this state machine in Python constants and
//! string comparisons; here it is a type.
//!
//! The CHECK stays in the DDL as well. It is not redundant: it constrains rows written
//! by raw SQL, by seeders and by any future import, which is where v1's drift actually
//! happened.

use laravel::Enum;
use laravel::model::model;
use serde::{Deserialize, Serialize};

/// The four settings `policy.setting`'s CHECK permits, in v1's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    /// The permission belongs to the internal agent and is not user-gateable.
    Internal,
    Allow,
    Ask,
    Deny,
}

#[model(table = "policy")]
pub struct Policy {
    pub id: i64,
    pub channel: String,
    pub permission: String,
    pub setting: Setting,
}
