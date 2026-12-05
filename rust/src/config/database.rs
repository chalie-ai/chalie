//! The `database` configuration section — the one place v2 says which database it
//! opens (PORTING_PLAN.md §5, §12.13, §12.15, decision 18 option D).
//!
//! WHY THIS FILE EXISTS
//! --------------------
//! The framework's built-in default is `default = "postgres"` with no connections
//! (§15's option B says SQLite only, and `Cargo.toml` never enables
//! `database-postgres`). Without a section of our own the application fails to boot,
//! or boots pointed at a server that does not exist. So this is not decoration: a
//! missing `#[config::section]` is a silently wrong default.
//!
//! ONE FILE, NO VERSION IN THE NAME
//! --------------------------------
//! Decision 18 option D: one long-lived database file, migrated in place,
//! forward-only. v1 built `data/chalie-<version>.sqlite` per release and copied rows
//! forward; that filename scheme is dead (§12.27), and the constant below is the
//! shape that replaces it. Nothing in v2 may put a version number into it.
//!
//! STILL OPEN, AND DELIBERATELY NOT WIRED HERE
//! -------------------------------------------
//! * `file_index.sqlite` and `mcp_tools.sqlite` are separate SQLite files with their
//!   own schemas. `mcp_tools` is not in the initial migration at all (§12.22,
//!   plan/security-mcp.md), and folding it in or registering a second connection is
//!   decision 1's answer, not pass 1A's. Only the main connection is declared here.
//! * Decision 17 moves `deployment_domain` and `ssl_enabled` out of the `settings`
//!   table and into configuration. That config-override layer does not exist yet
//!   (§16.1); when it lands, its section goes beside this one.

use laravel::config::Env;
use laravel::config::database::{ConnectionConfig, Database};

/// The connection name v2 uses everywhere. Named as a constant so `db:seed`, the
/// migrator and any later `->connection(...)` say the same thing.
pub const CONNECTION: &str = "sqlite";

/// The single long-lived database file, relative to the application's base path
/// unless given as absolute. Under `storage/`, which `.gitignore` keeps out of the
/// repository along with its `-wal` and `-shm` sidecars — never commit a database.
pub const DEFAULT_DATABASE: &str = "storage/app/chalie.sqlite";

/// The environment variable that overrides the file. The desktop sidecar and the
/// installer pass an absolute path here (decision 7, §12.9); the acceptance test
/// passes one too, so the production file is never the one a test migrates.
pub const DATABASE_ENV: &str = "CHALIE_DATABASE";

/// Reads the section.
///
/// Order matters, and it is the order the framework documents:
///
/// 1. start from `Database::default()`;
/// 2. take the connection NAME from `DB_CONNECTION`, defaulting to `sqlite` — this is
///    the deliberate difference from the framework, whose default is `postgres`;
/// 3. declare our own `sqlite` connection;
/// 4. `apply_env` LAST, so `DATABASE_URL`, `DB_MAX_CONNECTIONS` and the rest still
///    win. That is the documented 12-factor escape hatch, and it is how
///    `migrate` gets pointed at a file that is not the live one.
#[laravel::config::section]
fn database(env: &Env) -> Database {
    // Struct literal rather than `default()` then assignment: clippy's
    // `field_reassign_with_default` is denied by `-D warnings`, so the two-step form
    // fails the gate. Behaviour is identical.
    let mut database = Database {
        default: env
            .get::<String>("DB_CONNECTION")
            .unwrap_or_else(|| CONNECTION.to_owned()),
        ..Default::default()
    };

    let path = env
        .get::<String>(DATABASE_ENV)
        .unwrap_or_else(|| DEFAULT_DATABASE.to_owned());

    // `mode=rwc` creates the file when it is absent, which is what lets a fresh
    // install run `migrate` with no setup step.
    //
    // `journal_mode=wal` matches what v1's live file already runs with — §12.27
    // measured `chalie-1.4.1.sqlite` with a 6,006,992 B `-wal` and a `-shm` beside
    // it. `busy_timeout` is a v2 choice, not a ported v1 value: with one process and
    // a pool of connections, a 5 s wait is what stops a concurrent writer failing a
    // query instantly. Both are visible in `PRAGMA journal_mode` / `PRAGMA busy_timeout`.
    let url = format!("sqlite://{path}?mode=rwc&journal_mode=wal&busy_timeout=5000");

    database.add_connection(CONNECTION, ConnectionConfig::new(url));

    database.apply_env(env);

    database
}
