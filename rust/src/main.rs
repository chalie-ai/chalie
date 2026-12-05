//! The `chalie` binary.
//!
//! Laravel's own console owns the command line: `chalie migrate`,
//! `chalie migrate:status`, `chalie db:seed`, `chalie serve`. The binary is a
//! two-line shim so the application is described in exactly one place
//! ([`app::configure`]), which is also what the tests boot.

use std::process::ExitCode;

fn main() -> ExitCode {
    app::configure().run()
}
