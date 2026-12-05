//! Cargo does not notice files added to or removed from `database/migrations`, and
//! `migrations!` embeds that directory into the binary at compile time — so a new
//! migration file is silently invisible without this (PORTING_PLAN.md §6.5, and the
//! framework's own "Rebuilding after adding a migration" note).
//!
//! `database/schema` is watched too: pass 1A does not ship a squashed schema dump
//! yet (that needs the `sqlite3` CLI and is a `schema:dump` step), but the moment
//! one lands it must trigger a rebuild for the same reason.

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/seeders");
    println!("cargo::rerun-if-changed=database/schema");
    println!("cargo::rerun-if-changed=build.rs");
}
