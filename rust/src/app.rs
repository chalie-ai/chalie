//! Application wiring — the one place the builder is assembled (PORTING_PLAN.md §5).
//!
//! `configure()` is shared by the binary (`src/main.rs`) and the tests
//! (`src/testing.rs`), which is what makes the vec0 registration proof in
//! [`crate::db`] true of the shipped application and of the test database alike.

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

// Embeds `database/migrations` into the binary at compile time.
//
// The directory is flat — `migrations!` does not scan subdirectories — and
// `build.rs` watches it, because Cargo does not otherwise notice a new file
// (framework docs, "Rebuilding after adding a migration").
//
// A `///` here is a warning, not a doc: rustdoc generates nothing for a macro
// invocation, so `cargo clippy -D warnings` fails on it. Measured 5 Dec 2026.
laravel::db::migrations!(fn migrations = "database/migrations");

/// Builds the Chalie application description.
///
/// `crate::db::register()` runs before the builder is constructed on purpose:
/// `sqlite3_auto_extension` only affects connections opened after it, and the
/// framework opens its pool while the application boots. Calling it here —
/// rather than in `main` — is what makes `vec0` visible to `migrate`, to
/// `db:seed`, to `serve`, and to `cargo test` from one code path.
pub fn configure() -> ApplicationBuilder {
    crate::db::register();

    Application::configure()
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.routes(crate::routes::routes);
        })
}
