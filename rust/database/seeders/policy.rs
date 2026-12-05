//! The policy seeder — the versioned, re-tightening replacement for
//! `PolicyManager.apply_seed()` (PORTING_PLAN.md §16.5 item 4, §12.22, §12.25).
//!
//! WHY THIS IS NOT A TRANSLATION OF THE PYTHON
//! -------------------------------------------
//! `backend/services/policy_manager.py:203` `apply_seed()` is two passes: `INSERT OR
//! IGNORE` for every seeded triple, then `delete_unseeded`. Insert-or-ignore can only ever
//! ADD a row. Once a row exists its `setting` is never read again, so a row that drifted
//! away from the seed stays drifted forever — and it did: the live `policy` table on this
//! machine holds 125 of its 249 triples with a `setting` that disagrees with
//! `policy_defaults.json` (§12.25). That module's own docstring calls the seed file "the
//! single source of truth for the policy table" while the code makes it first-writer-wins
//! history. That is the behaviour pass 1A is told to replace.
//!
//! WHAT THIS DOES INSTEAD
//! ----------------------
//! 1. One `INSERT … ON CONFLICT (channel, permission) DO UPDATE SET setting =
//!    excluded.setting` per batch, so the seed is authoritative for every triple it names:
//!    a missing row is inserted AND an existing row is pulled back to the seeded value.
//!    `UNIQUE (channel, permission)` (`backend/schema.sql:799`) is the arbiter, so there is
//!    no read-modify-write race.
//! 2. Rows the seed does NOT name are never touched. Python's `delete_unseeded` reap is
//!    deliberately NOT ported: pass 1A is told to never touch rows outside the seed, and
//!    the reap is the dangerous half anyway — MCP tool permissions are created lazily and
//!    are legitimately absent from the seed (`policy_manager.py:212`). Retiring a
//!    permission is therefore a forward migration in v2, not a seed-file edit. Reported to
//!    Dylan as a deliberate behaviour change from v1.
//! 3. The seed carries a VERSION, stamped into `settings` (`policy_seed_version`) on every
//!    run, so a database can state which seed shape it converged to. v1 had no such thing,
//!    which is why the drift was invisible.
//!
//! The seed rows are a byte-identical copy of
//! `backend/abilities/assets/policy_defaults.json`, kept at
//! `database/seeders/assets/policy_defaults.json` — verified with `cmp` and
//! `shasum -a 256` on 5 Dec 2026 (sha256
//! f4a48ed891ee4ae0190af7c6f0fb2788ab4b555e18707bff7e24a163a38df1bf). Nothing was omitted:
//! the 83 distinct permissions in that file are all tool abilities (`bash.read`,
//! `list.rename`, `email.send`, …) and none names `episodes_fts`, `episodes_vec` or
//! `lists_vec`, so decision 20's three deletions cost zero seed rows. Checked against the
//! asset, not assumed.
//!
//! WHY THE WORK IS NOT IN THE `#[seeder]` ITSELF
//! ---------------------------------------------
//! A `#[seeder]` body runs at most once per seeding run — `laravel::db::__seed` memoises by
//! name inside a run (measured in `laravel-rust-database-0.2.0/src/db/seeders.rs:150`);
//! outside a run it runs every time. So the work lives in [`apply`], a plain async function
//! that always runs, and [`policy`] is the thin `#[seeder]` wrapper `db:seed` discovers.
//! That is also what lets a test call it twice and watch the second call re-tighten a row.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, seeder};
use serde::Deserialize;

/// Which seed this seeder converges to.
///
/// `1.4.1` is the Chalie version whose `policy_defaults.json` was copied in (`VERSION` at
/// the pass 1A baseline, commit `cf9fa264`). `-1` is the v2 revision: bump it whenever the
/// asset changes and the next run stamps the new value and re-tightens every seeded row.
pub const POLICY_SEED_VERSION: &str = "1.4.1-1";

/// The `settings` key the applied version is recorded under.
pub const POLICY_SEED_VERSION_KEY: &str = "policy_seed_version";

/// The seed, verbatim.
const SEED_JSON: &str = include_str!("assets/policy_defaults.json");

/// The `CHECK` domain of `policy.setting`, from `backend/schema.sql:797`. Checked in Rust
/// before any SQL runs, so a bad asset names the triple that is wrong instead of failing a
/// 100-row batch with an opaque constraint error.
const SETTINGS: &[&str] = &["internal", "allow", "ask", "deny"];

/// Triples per upsert statement: 3 bound fields x 100 = 300 parameters, far inside SQLite's
/// 32,766-variable ceiling, and 249 triples become 3 statements.
const BATCH: usize = 100;

/// One seeded triple: `{"channel": …, "permission": …, "setting": …}`.
#[derive(Deserialize)]
struct SeedRow {
    channel: String,
    permission: String,
    setting: String,
}

/// What one pass of the seeder found and did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Triples the seed names.
    pub seeded: usize,
    /// Rows inserted because the table did not have them.
    pub inserted: usize,
    /// Rows pulled back to the seeded value. Always 0 on a converged table; on a
    /// v1-upgraded database this is the number v1 could never have fixed.
    pub retightened: usize,
    /// Rows in `policy` the seed does not name — kept, never reaped.
    pub unseeded: usize,
}

/// Parse and validate the seed asset.
///
/// # Errors
/// When the asset is not the expected JSON array, when a `setting` is outside the `CHECK`
/// domain, or when the same `(channel, permission)` appears twice.
fn seed() -> laravel::Result<Vec<SeedRow>> {
    let rows: Vec<SeedRow> = serde_json::from_str(SEED_JSON).map_err(|error| {
        laravel::Error::msg(format!("policy seed asset is unreadable: {error}"))
    })?;

    if rows.is_empty() {
        return Err(laravel::Error::msg("policy seed asset is empty"));
    }

    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    for row in &rows {
        if !SETTINGS.contains(&row.setting.as_str()) {
            return Err(laravel::Error::msg(format!(
                "policy seed triple `{} / {}` has setting `{}`, outside {}",
                row.channel,
                row.permission,
                row.setting,
                SETTINGS.join(" | ")
            )));
        }

        if !seen.insert((row.channel.clone(), row.permission.clone())) {
            return Err(laravel::Error::msg(format!(
                "policy seed lists `{} / {}` twice",
                row.channel, row.permission
            )));
        }
    }

    Ok(rows)
}

/// Converge `policy` to the seed: insert what is missing, UPDATE what drifted, and touch
/// nothing else. Runs every time it is called — it is not memoised like a `#[seeder]`.
///
/// # Errors
/// On a seed-asset problem or a failed statement.
pub async fn apply() -> laravel::Result<Report> {
    let rows = seed()?;

    // Read what is there once. This is a reference table of a few hundred rows, so one scan
    // beats 249 point lookups, and it yields honest inserted / re-tightened counts instead
    // of a guess from `rows_affected`, which SQLite reports the same for an upsert that
    // changed a row and one that did not.
    let existing = db::query!("SELECT channel, permission, setting FROM policy")
        .select()
        .await?;

    let mut current: BTreeMap<(String, String), String> = BTreeMap::new();

    for row in &existing {
        current.insert(
            (
                row.try_get::<String>("channel")?,
                row.try_get::<String>("permission")?,
            ),
            row.try_get::<String>("setting")?,
        );
    }

    let seeded: BTreeSet<(String, String)> = rows
        .iter()
        .map(|row| (row.channel.clone(), row.permission.clone()))
        .collect();

    let mut report = Report {
        seeded: rows.len(),
        ..Default::default()
    };

    for row in &rows {
        match current.get(&(row.channel.clone(), row.permission.clone())) {
            None => report.inserted += 1,
            Some(setting) if *setting != row.setting => report.retightened += 1,
            Some(_) => {}
        }
    }

    report.unseeded = current.keys().filter(|key| !seeded.contains(*key)).count();

    // Batched upsert. `{...batch(channel, permission, setting)}` expands to one
    // parenthesised, fully-bound row per item — the framework's "Inserting many rows"
    // expansion — so no triple is ever string-formatted into SQL text.
    for batch in rows.chunks(BATCH) {
        db::query!(
            "INSERT INTO policy (channel, permission, setting)
                VALUES {...batch(channel, permission, setting)}
             ON CONFLICT (channel, permission) DO UPDATE SET setting = excluded.setting"
        )
        .insert()
        .await?;
    }

    // Stamp the version, so a database can state which seed it converged to. This is a
    // `settings` row, not a new table: `settings` is already Chalie's key/value ledger and
    // pass 1A seeds it alongside this seeder (see `settings.rs`).
    let key = POLICY_SEED_VERSION_KEY;
    let value = POLICY_SEED_VERSION;
    let description = "Version of the policy seed this database has converged to";

    db::query!(
        "INSERT INTO settings (key, value, value_type, description, is_sensitive)
            VALUES ({key}, {value}, 'string', {description}, 0)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value"
    )
    .insert()
    .await?;

    Ok(report)
}

/// Seed `policy` from the versioned asset. `db:seed policy`.
#[seeder(without_events)]
pub async fn policy() -> laravel::Result<()> {
    apply().await?;

    Ok(())
}
