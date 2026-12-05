//! The test harness — every `tests/` file starts from here.
//!
//! Shape is the framework's own (docs `testing.md`, "Configuring your tests"):
//! `configure()` chains `for_testing` onto the SHIPPED application description from
//! [`crate::app::configure`], so a test runs the same wiring the binary runs —
//! including [`crate::db::register`], which is why "vec0 is loaded" is proven of the
//! test database and of the shipped app by one code path.
//!
//! WHY `DATABASE_URL` IS FORCED HERE AND NOT LEFT TO `.env`
//! --------------------------------------------------------
//! `refresh_database()` reads `DATABASE_URL`, and `src/config/database.rs` calls
//! `Database::apply_env` LAST, so `DATABASE_URL` overrides the `sqlite` connection
//! this crate declares. Forcing it to `sqlite::memory:` means no test can ever
//! migrate or seed the real file at `storage/app/chalie.sqlite` — with `CHALIE_DATABASE`
//! unset, that is the file a test would otherwise hit.
//!
//! The framework special-cases an in-memory database for `refresh_database`: it takes
//! no file slot and gives each test its own database, so tests run in parallel and
//! leave zero files on disk (docs `migrations.md`, "Running migrations in tests";
//! `migrations/refresh.rs`).
//!
//! THE CONSEQUENCE TO KNOW
//! -----------------------
//! `sqlite::memory:` cannot carry `journal_mode=wal`, so a test never exercises the
//! WAL path the live file runs with. The WAL/busy_timeout wiring is therefore asserted
//! against a FILE-backed database in `tests/pass_1a_acceptance.rs`, not here.
//!
//! `SESSION_DRIVER`/`CACHE_STORE`/`QUEUE_CONNECTION` are the framework's documented
//! fast test defaults. `BCRYPT_ROUNDS=4` is the framework's own testing value —
//! `hashing.md`: "Tests using `for_testing` automatically hash with fewer rounds".

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Builds a fresh application for one test. Named by `#[laravel::test(app = …)]`.
pub fn create() -> Application {
    configure().create()
}

/// The test application description: the shipped one, plus test overrides.
///
/// Override for a single test by chaining from here —
/// `app::testing::configure().with_env("K", "v").create()` — rather than by editing
/// this list, so the shared baseline stays one screen long.
pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            // Load-bearing: see the header. Keeps every test off the real database.
            ("DATABASE_URL", "sqlite::memory:"),
            ("CACHE_STORE", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
        ])
        .refresh_database()
}
