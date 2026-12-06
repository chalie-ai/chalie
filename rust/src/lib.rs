//! Chalie v2 application crate. Laravel and `tests/` reach this crate as `app`.
//!
//! Every `mod` line here is load-bearing: a missing `mod` silently skips the file
//! and its attributes, so a `#[seeder]` or `#[model]` in an unmounted module simply
//! does not exist at run time.

pub mod app;
pub mod config;
pub mod db;
pub mod dto;
pub mod http;
pub mod models;
pub mod routes;
pub mod testing;

/// Seeders live beside the migrations, not under `src/`, and are mounted from
/// `database/seeders` exactly as the framework's seeding guide prescribes.
/// `db:seed` finds each `#[seeder]` through its inventory registration, so the
/// only wiring a new seeder needs is a `mod` line in `database/seeders/mod.rs`.
#[path = "../database/seeders/mod.rs"]
pub mod seeders;

/// `configure()` re-exported at the crate root.
///
/// Without it the binary has to say `app::app::configure()` — the crate is named
/// `app` and it contains a module also named `app`. Measured 5 Dec 2026: with only
/// `app::configure()` in `src/main.rs` the build fails E0425 "cannot find function
/// `configure` in crate `app`".
pub use app::configure;
