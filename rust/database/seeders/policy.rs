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
//! The 249 triples are inline below as `POLICY_SEED`, transcribed mechanically from
//! `backend/abilities/assets/policy_defaults.json` at `cf9fa264` (sha256 of that source
//! f4a48ed891ee4ae0190af7c6f0fb2788ab4b555e18707bff7e24a163a38df1bf, which the removed asset
//! copy matched byte for byte under `cmp` on 5 Dec 2026). There is no asset file and no parse
//! step: the seed is compiled data, so nothing has to ship beside the binary. Nothing was
//! omitted — the 83 distinct permissions are all tool abilities (`bash.read`, `list.rename`,
//! `email.send`, …) and none names `episodes_fts`, `episodes_vec` or `lists_vec`, so decision
//! 20's three deletions cost zero seed rows.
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

/// Which seed this seeder converges to.
///
/// `1.4.1` is the Chalie version whose `policy_defaults.json` was copied in (`VERSION` at
/// the pass 1A baseline, commit `cf9fa264`). `-1` is the v2 revision: bump it whenever the
/// asset changes and the next run stamps the new value and re-tightens every seeded row.
pub const POLICY_SEED_VERSION: &str = "1.4.1-1";

/// The `settings` key the applied version is recorded under.
pub const POLICY_SEED_VERSION_KEY: &str = "policy_seed_version";

/// Triples per upsert statement: 3 bound fields x 100 = 300 parameters, far inside SQLite's
/// 32,766-variable ceiling, and 249 triples become 3 statements.
const BATCH: usize = 100;

/// One seeded triple: `(channel, permission, setting)`.
type Triple = (&'static str, &'static str, &'static str);

/// The seed, as compiled data.
///
/// `setting` is constrained by `CHECK (setting IN ('internal','allow','ask','deny'))` and each
/// pair by `UNIQUE (channel, permission)` (`backend/schema.sql:797,799`), so a mistyped entry
/// fails the next `db:seed` on the database itself rather than needing a validation pass here.
const POLICY_SEED: &[Triple] = &[
    ("chat", "bash.compound", "ask"),
    ("chat", "bash.installation", "ask"),
    ("chat", "bash.modify_file", "ask"),
    ("chat", "bash.read", "allow"),
    ("chat", "bash.remote_execution", "ask"),
    ("chat", "bash.web_fetch", "ask"),
    ("chat", "calendar.create_event", "ask"),
    ("chat", "calendar.delete_event", "ask"),
    ("chat", "calendar.get_event", "ask"),
    ("chat", "calendar.list_events", "ask"),
    ("chat", "calendar.update_event", "ask"),
    ("chat", "contacts.get", "ask"),
    ("chat", "contacts.list", "ask"),
    ("chat", "email.download", "ask"),
    ("chat", "email.draft", "ask"),
    ("chat", "email.forward", "ask"),
    ("chat", "email.manage", "ask"),
    ("chat", "email.read", "ask"),
    ("chat", "email.reply", "ask"),
    ("chat", "email.search", "ask"),
    ("chat", "email.send", "ask"),
    ("chat", "edit_file", "allow"),
    ("chat", "write_file", "allow"),
    ("chat", "make_dir", "allow"),
    ("chat", "delete", "allow"),
    ("chat", "set_permissions", "allow"),
    ("chat", "move", "allow"),
    ("chat", "home.control", "ask"),
    ("chat", "home.get_state", "allow"),
    ("chat", "home.list_automations", "allow"),
    ("chat", "home.list_devices", "allow"),
    ("chat", "home.subscribe_events", "allow"),
    ("chat", "home.trigger_automation", "ask"),
    ("chat", "image_search", "allow"),
    ("chat", "imessage.send", "allow"),
    ("chat", "list.add", "allow"),
    ("chat", "list.check", "allow"),
    ("chat", "list.clear", "allow"),
    ("chat", "list.create", "allow"),
    ("chat", "list.delete", "ask"),
    ("chat", "list.list_all", "allow"),
    ("chat", "list.remove", "allow"),
    ("chat", "list.rename", "allow"),
    ("chat", "list.view", "allow"),
    ("chat", "mcp_manager.add", "internal"),
    ("chat", "mcp_manager.disable", "internal"),
    ("chat", "mcp_manager.enable", "internal"),
    ("chat", "mcp_manager.list", "internal"),
    ("chat", "programming_docs_search", "allow"),
    ("chat", "question", "allow"),
    ("chat", "run_script", "allow"),
    ("chat", "schedule.cancel", "allow"),
    ("chat", "schedule.create", "allow"),
    ("chat", "schedule.list", "allow"),
    ("chat", "schedule.search", "allow"),
    ("chat", "schedule.update", "allow"),
    ("chat", "search_files.glob", "allow"),
    ("chat", "search_files.grep", "allow"),
    ("chat", "telegram.send", "allow"),
    ("chat", "text_to_speech", "internal"),
    ("chat", "timer", "internal"),
    ("chat", "ubiquiti.authorize_guest", "ask"),
    ("chat", "ubiquiti.block_client", "ask"),
    ("chat", "ubiquiti.create_port_forward", "ask"),
    ("chat", "ubiquiti.device_status", "allow"),
    ("chat", "ubiquiti.disconnect_client", "ask"),
    ("chat", "ubiquiti.list_clients", "allow"),
    ("chat", "ubiquiti.list_devices", "allow"),
    ("chat", "ubiquiti.list_port_forwards", "allow"),
    ("chat", "ubiquiti.list_traffic_rules", "allow"),
    ("chat", "ubiquiti.list_wifi", "allow"),
    ("chat", "ubiquiti.locate_device", "ask"),
    ("chat", "ubiquiti.power_cycle_port", "ask"),
    ("chat", "ubiquiti.restart_device", "ask"),
    ("chat", "ubiquiti.site_health", "allow"),
    ("chat", "ubiquiti.stop_locate_device", "ask"),
    ("chat", "ubiquiti.unblock_client", "ask"),
    ("chat", "ubiquiti.update_port_forward", "ask"),
    ("chat", "ubiquiti.update_traffic_rule", "ask"),
    ("chat", "ubiquiti.update_wifi", "ask"),
    ("chat", "user_device", "allow"),
    ("chat", "vision", "allow"),
    ("chat", "weather", "allow"),
    ("external_agent", "bash.compound", "deny"),
    ("external_agent", "bash.installation", "deny"),
    ("external_agent", "bash.modify_file", "deny"),
    ("external_agent", "bash.read", "deny"),
    ("external_agent", "bash.remote_execution", "deny"),
    ("external_agent", "bash.web_fetch", "deny"),
    ("external_agent", "calendar.create_event", "deny"),
    ("external_agent", "calendar.delete_event", "deny"),
    ("external_agent", "calendar.get_event", "deny"),
    ("external_agent", "calendar.list_events", "deny"),
    ("external_agent", "calendar.update_event", "deny"),
    ("external_agent", "contacts.get", "deny"),
    ("external_agent", "contacts.list", "deny"),
    ("external_agent", "email.download", "deny"),
    ("external_agent", "email.draft", "deny"),
    ("external_agent", "email.forward", "deny"),
    ("external_agent", "email.manage", "deny"),
    ("external_agent", "email.read", "deny"),
    ("external_agent", "email.reply", "deny"),
    ("external_agent", "email.search", "deny"),
    ("external_agent", "email.send", "deny"),
    ("external_agent", "edit_file", "allow"),
    ("external_agent", "write_file", "allow"),
    ("external_agent", "make_dir", "allow"),
    ("external_agent", "delete", "allow"),
    ("external_agent", "set_permissions", "allow"),
    ("external_agent", "move", "allow"),
    ("external_agent", "home.control", "deny"),
    ("external_agent", "home.get_state", "allow"),
    ("external_agent", "home.list_automations", "allow"),
    ("external_agent", "home.list_devices", "allow"),
    ("external_agent", "home.subscribe_events", "allow"),
    ("external_agent", "home.trigger_automation", "deny"),
    ("external_agent", "image_search", "allow"),
    ("external_agent", "imessage.send", "deny"),
    ("external_agent", "list.add", "allow"),
    ("external_agent", "list.check", "allow"),
    ("external_agent", "list.clear", "allow"),
    ("external_agent", "list.create", "allow"),
    ("external_agent", "list.delete", "deny"),
    ("external_agent", "list.list_all", "allow"),
    ("external_agent", "list.remove", "allow"),
    ("external_agent", "list.rename", "allow"),
    ("external_agent", "list.view", "allow"),
    ("external_agent", "mcp_manager.add", "internal"),
    ("external_agent", "mcp_manager.disable", "internal"),
    ("external_agent", "mcp_manager.enable", "internal"),
    ("external_agent", "mcp_manager.list", "internal"),
    ("external_agent", "programming_docs_search", "allow"),
    ("external_agent", "question", "allow"),
    ("external_agent", "run_script", "deny"),
    ("external_agent", "schedule.cancel", "deny"),
    ("external_agent", "schedule.create", "deny"),
    ("external_agent", "schedule.list", "allow"),
    ("external_agent", "schedule.search", "allow"),
    ("external_agent", "schedule.update", "deny"),
    ("external_agent", "search_files.glob", "allow"),
    ("external_agent", "search_files.grep", "allow"),
    ("external_agent", "telegram.send", "deny"),
    ("external_agent", "text_to_speech", "internal"),
    ("external_agent", "timer", "internal"),
    ("external_agent", "ubiquiti.authorize_guest", "deny"),
    ("external_agent", "ubiquiti.block_client", "deny"),
    ("external_agent", "ubiquiti.create_port_forward", "deny"),
    ("external_agent", "ubiquiti.device_status", "allow"),
    ("external_agent", "ubiquiti.disconnect_client", "deny"),
    ("external_agent", "ubiquiti.list_clients", "allow"),
    ("external_agent", "ubiquiti.list_devices", "allow"),
    ("external_agent", "ubiquiti.list_port_forwards", "allow"),
    ("external_agent", "ubiquiti.list_traffic_rules", "allow"),
    ("external_agent", "ubiquiti.list_wifi", "allow"),
    ("external_agent", "ubiquiti.locate_device", "deny"),
    ("external_agent", "ubiquiti.power_cycle_port", "deny"),
    ("external_agent", "ubiquiti.restart_device", "deny"),
    ("external_agent", "ubiquiti.site_health", "allow"),
    ("external_agent", "ubiquiti.stop_locate_device", "deny"),
    ("external_agent", "ubiquiti.unblock_client", "deny"),
    ("external_agent", "ubiquiti.update_port_forward", "deny"),
    ("external_agent", "ubiquiti.update_traffic_rule", "deny"),
    ("external_agent", "ubiquiti.update_wifi", "deny"),
    ("external_agent", "user_device", "deny"),
    ("external_agent", "vision", "allow"),
    ("external_agent", "weather", "allow"),
    ("subconscious", "bash.compound", "deny"),
    ("subconscious", "bash.installation", "deny"),
    ("subconscious", "bash.modify_file", "deny"),
    ("subconscious", "bash.read", "deny"),
    ("subconscious", "bash.remote_execution", "deny"),
    ("subconscious", "bash.web_fetch", "deny"),
    ("subconscious", "calendar.create_event", "deny"),
    ("subconscious", "calendar.delete_event", "deny"),
    ("subconscious", "calendar.get_event", "deny"),
    ("subconscious", "calendar.list_events", "deny"),
    ("subconscious", "calendar.update_event", "deny"),
    ("subconscious", "contacts.get", "deny"),
    ("subconscious", "contacts.list", "deny"),
    ("subconscious", "email.download", "deny"),
    ("subconscious", "email.draft", "deny"),
    ("subconscious", "email.forward", "deny"),
    ("subconscious", "email.manage", "deny"),
    ("subconscious", "email.read", "deny"),
    ("subconscious", "email.reply", "deny"),
    ("subconscious", "email.search", "deny"),
    ("subconscious", "email.send", "deny"),
    ("subconscious", "edit_file", "allow"),
    ("subconscious", "write_file", "allow"),
    ("subconscious", "make_dir", "allow"),
    ("subconscious", "delete", "allow"),
    ("subconscious", "set_permissions", "allow"),
    ("subconscious", "move", "allow"),
    ("subconscious", "home.control", "deny"),
    ("subconscious", "home.get_state", "allow"),
    ("subconscious", "home.list_automations", "allow"),
    ("subconscious", "home.list_devices", "allow"),
    ("subconscious", "home.subscribe_events", "deny"),
    ("subconscious", "home.trigger_automation", "deny"),
    ("subconscious", "image_search", "allow"),
    ("subconscious", "imessage.send", "deny"),
    ("subconscious", "list.add", "allow"),
    ("subconscious", "list.check", "allow"),
    ("subconscious", "list.clear", "allow"),
    ("subconscious", "list.create", "allow"),
    ("subconscious", "list.delete", "deny"),
    ("subconscious", "list.list_all", "allow"),
    ("subconscious", "list.remove", "allow"),
    ("subconscious", "list.rename", "allow"),
    ("subconscious", "list.view", "allow"),
    ("subconscious", "mcp_manager.add", "internal"),
    ("subconscious", "mcp_manager.disable", "internal"),
    ("subconscious", "mcp_manager.enable", "internal"),
    ("subconscious", "mcp_manager.list", "internal"),
    ("subconscious", "programming_docs_search", "allow"),
    ("subconscious", "question", "allow"),
    ("subconscious", "run_script", "deny"),
    ("subconscious", "schedule.cancel", "deny"),
    ("subconscious", "schedule.create", "deny"),
    ("subconscious", "schedule.list", "allow"),
    ("subconscious", "schedule.search", "allow"),
    ("subconscious", "schedule.update", "deny"),
    ("subconscious", "search_files.glob", "allow"),
    ("subconscious", "search_files.grep", "allow"),
    ("subconscious", "telegram.send", "deny"),
    ("subconscious", "text_to_speech", "internal"),
    ("subconscious", "timer", "internal"),
    ("subconscious", "ubiquiti.authorize_guest", "deny"),
    ("subconscious", "ubiquiti.block_client", "deny"),
    ("subconscious", "ubiquiti.create_port_forward", "deny"),
    ("subconscious", "ubiquiti.device_status", "allow"),
    ("subconscious", "ubiquiti.disconnect_client", "deny"),
    ("subconscious", "ubiquiti.list_clients", "allow"),
    ("subconscious", "ubiquiti.list_devices", "allow"),
    ("subconscious", "ubiquiti.list_port_forwards", "allow"),
    ("subconscious", "ubiquiti.list_traffic_rules", "allow"),
    ("subconscious", "ubiquiti.list_wifi", "allow"),
    ("subconscious", "ubiquiti.locate_device", "deny"),
    ("subconscious", "ubiquiti.power_cycle_port", "deny"),
    ("subconscious", "ubiquiti.restart_device", "deny"),
    ("subconscious", "ubiquiti.site_health", "allow"),
    ("subconscious", "ubiquiti.stop_locate_device", "deny"),
    ("subconscious", "ubiquiti.unblock_client", "deny"),
    ("subconscious", "ubiquiti.update_port_forward", "deny"),
    ("subconscious", "ubiquiti.update_traffic_rule", "deny"),
    ("subconscious", "ubiquiti.update_wifi", "deny"),
    ("subconscious", "user_device", "allow"),
    ("subconscious", "vision", "deny"),
    ("subconscious", "weather", "allow"),
];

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

/// Converge `policy` to the seed: insert what is missing, UPDATE what drifted, and touch
/// nothing else. Runs every time it is called — it is not memoised like a `#[seeder]`.
///
/// # Errors
/// On a failed statement.
pub async fn apply() -> laravel::Result<Report> {
    let rows = POLICY_SEED;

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
        .map(|(channel, permission, _)| ((*channel).to_string(), (*permission).to_string()))
        .collect();

    let mut report = Report {
        seeded: rows.len(),
        ..Default::default()
    };

    for &(channel, permission, setting) in rows {
        match current.get(&(channel.to_string(), permission.to_string())) {
            None => report.inserted += 1,
            Some(live) if live != setting => report.retightened += 1,
            Some(_) => {}
        }
    }

    report.unseeded = current.keys().filter(|key| !seeded.contains(*key)).count();

    // Batched upsert. `{...chunk(0, 1, 2)}` expands to one parenthesised, fully-bound row per
    // item — the framework's "Inserting many rows" expansion over tuple fields — so no triple
    // is ever string-formatted into SQL text.
    for chunk in rows.chunks(BATCH) {
        db::query!(
            "INSERT INTO policy (channel, permission, setting)
                VALUES {...chunk(0, 1, 2)}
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

/// Seed `policy` from the compiled seed. `db:seed policy`.
#[seeder(without_events)]
pub async fn policy() -> laravel::Result<()> {
    apply().await?;

    Ok(())
}
