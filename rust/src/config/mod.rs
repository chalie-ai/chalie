//! The application's configuration sections (PORTING_PLAN.md §5, §12.13).
//!
//! A `#[config::section]` function is registered by inventory, so mounting the
//! module in `src/lib.rs` is all the wiring it needs — but an unmounted module
//! means the section silently falls back to the framework's default, which for
//! `database` is PostgreSQL. That fallback is the failure mode this module
//! exists to prevent.

pub mod database;
