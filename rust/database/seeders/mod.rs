//! Chalie's seeders. `db:seed` runs the `default` one; each `#[seeder]` is also
//! callable by name (`db:seed policy`), and a test may call a seeder's `apply()`
//! directly as many times as it likes.
//!
//! EVERY `mod` LINE HERE IS LOAD-BEARING
//! -------------------------------------
//! Seeders register through `inventory`, which only sees code that is actually
//! compiled. A `#[seeder]` in a file that no `mod` line mounts is never registered,
//! never listed by `db:seed`, and silently absent — `src/lib.rs` mounts this
//! directory, and this file has to mount each seeder inside it. Measured 5 Dec 2026:
//! with only `mod database;` here, `policy.rs` and `settings.rs` did not take part in
//! the build at all.

pub mod policy;
pub mod settings;

mod database;

pub use database::database;
