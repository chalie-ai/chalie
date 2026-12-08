use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, seeder};

pub const POLICY_SEED_VERSION: &str = "1.4.3-1";

pub const POLICY_SEED_VERSION_KEY: &str = "policy_seed_version";

const BATCH: usize = 100;

type Triple = (&'static str, &'static str, &'static str);

const POLICY_SEED: &[Triple] = &[
    ("chat", "artifact_modify.delete", "allow"),
    ("chat", "artifact_modify.set_private", "allow"),
    ("chat", "artifact_modify.set_public", "allow"),
    ("chat", "artifact_search.glob", "allow"),
    ("chat", "artifact_search.grep", "allow"),
    ("chat", "bash.compound", "ask"),
    ("chat", "bash.installation", "ask"),
    ("chat", "bash.modify_file", "allow"),
    ("chat", "bash.read", "allow"),
    ("chat", "bash.remote_execution", "ask"),
    ("chat", "bash.web_fetch", "allow"),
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
    ("external_agent", "artifact_modify.delete", "deny"),
    ("external_agent", "artifact_modify.set_private", "allow"),
    ("external_agent", "artifact_modify.set_public", "deny"),
    ("external_agent", "artifact_search.glob", "allow"),
    ("external_agent", "artifact_search.grep", "allow"),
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
    ("subconscious", "artifact_modify.delete", "allow"),
    ("subconscious", "artifact_modify.set_private", "allow"),
    ("subconscious", "artifact_modify.set_public", "allow"),
    ("subconscious", "artifact_search.glob", "allow"),
    ("subconscious", "artifact_search.grep", "allow"),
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub seeded: usize,
    pub inserted: usize,
    pub retightened: usize,
    pub unseeded: usize,
}

pub async fn apply() -> laravel::Result<Report> {
    let rows = POLICY_SEED;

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

    for chunk in rows.chunks(BATCH) {
        db::query!(
            "INSERT INTO policy (channel, permission, setting)
                VALUES {...chunk(0, 1, 2)}
             ON CONFLICT (channel, permission) DO UPDATE SET setting = excluded.setting"
        )
        .insert()
        .await?;
    }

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

#[seeder(without_events)]
pub async fn policy() -> laravel::Result<()> {
    apply().await?;

    Ok(())
}
