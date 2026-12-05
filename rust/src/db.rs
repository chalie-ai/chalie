//! SQLite extension wiring.
//!
//! SPIKE 0a (§15.1) measured five ways of getting `vec0` to the framework's pooled
//! connections and only one of them works:
//!
//! | path | measured result |
//! |---|---|
//! | **static** — `sqlite-vec`'s C compiled into this binary, registered
//!   process-wide with `sqlite3_auto_extension` | `PRAGMA module_list` shows `fts5`
//!   AND `vec0`; `vec_version()` → `v0.1.9`; `CREATE VIRTUAL TABLE … vec0` OK |
//! | SQL `SELECT load_extension(…)` | `not authorized` in EVERY mode — sqlx compiles
//!   SQLite with `ENABLE_LOAD_EXTENSION` but never authorises the SQL function |
//! | `ConnectionConfig::initialize` hook | pool timeout on every probe, 0-byte
//!   database file. The path does not boot |
//! | nothing | `no such module: vec0` — the exact Python-side failure, on the Rust side |
//!
//! So: no shared library, no `dlopen`, no `load_extension`. `register()` is called
//! once, before anything opens a connection, and it applies to every SQLite
//! connection the process makes from then on.
//!
//! `fts5` needs no registration at all: the SQLite amalgamation that
//! `libsqlite3-sys` (bundled) compiles in is built with `ENABLE_FTS5` (§15).

use std::sync::Once;

/// Guard so repeated calls are free and the extension list is only appended to once.
static REGISTER: Once = Once::new();

/// The real shape of a SQLite auto-extension entry point.
///
/// `sqlite-vec` declares its init as `pub fn sqlite3_vec_init();` — no arguments, no
/// return — because the crate only ever hands the pointer to `sqlite3_auto_extension`.
/// SQLite calls it as
/// `int sqlite3_vec_init(sqlite3*, char **pzErr, const sqlite3_api_routines*)`, so the
/// pointer is reinterpreted to that shape. Naming the target type satisfies
/// `clippy::missing_transmute_annotations`, which `-D warnings` in the gate turns into a
/// build failure (measured 5 Dec 2026: the unannotated form fails `make clippy`).
type VecInit = unsafe extern "C" fn(
    *mut libsqlite3_sys::sqlite3,
    *mut *mut std::os::raw::c_char,
    *const libsqlite3_sys::sqlite3_api_routines,
) -> std::os::raw::c_int;

/// Registers `vec0` as a process-wide automatic SQLite extension.
///
/// `sqlite3_auto_extension` records the entry point in SQLite's process-global
/// auto-extension list, which every NEW connection runs as it opens. It must
/// therefore happen before the first connection in the process is made — see
/// [`crate::app::configure`], which calls this before building the application.
///
/// Safe to call any number of times; only the first call registers.
pub fn register() {
    REGISTER.call_once(|| {
        // SAFETY: `sqlite3_auto_extension` is the C API SQLite provides for exactly
        // this, and it is documented as thread-safe for appending to the list.
        // `sqlite_vec::sqlite3_vec_init` is declared by the `sqlite-vec` crate with
        // no arguments, while the real entry point takes the standard
        // `(sqlite3*, char**, const sqlite3_api_routines*)` triple, so the pointer
        // is reinterpreted to the type SQLite expects. The transmute mirrors the
        // upstream crate's own example and cannot be expressed as a safe cast.
        //
        // Both this call and sqlx's driver resolve to the SAME linked copy of
        // SQLite: Cargo.lock pins `libsqlite3-sys` to a single 0.40.0 and the
        // `bundled` feature compiles the amalgamation once for the whole graph. If
        // they were two copies, the list would be registered on one library and the
        // other would never see it, which is what "no such module: vec0" looks like.
        unsafe {
            libsqlite3_sys::sqlite3_auto_extension(Some(
                std::mem::transmute::<*const (), VecInit>(
                    sqlite_vec::sqlite3_vec_init as *const (),
                ),
            ));
        }
    });
}

/// Which SQLite modules the current connection can `CREATE VIRTUAL TABLE … USING`.
///
/// The pass 1A acceptance test asserts both `fts5` and `vec0` are in here, so this
/// is the one place the extension wiring is proven rather than assumed.
pub async fn modules() -> laravel::Result<Vec<String>> {
    use laravel::db;

    let rows = db::query!("PRAGMA module_list").select().await?;

    let mut names = Vec::with_capacity(rows.len());

    for row in &rows {
        let name: String = row.try_get(0)?;
        names.push(name);
    }

    Ok(names)
}

/// The loaded `vec0` version, e.g. `v0.1.9`. Errors if the module is not loaded.
pub async fn vec_version() -> laravel::Result<String> {
    use laravel::db;

    let version = db::query!("SELECT vec_version()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();

    Ok(version)
}
