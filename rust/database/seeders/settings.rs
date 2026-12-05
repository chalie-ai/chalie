//! The settings seeder — the four default keys `backend/schema.sql` inserts inline
//! (`schema.sql:167`, `:170`, `:173`, `:176`), as a versioned `#[seeder]`.
//!
//! In v1 these were four `INSERT OR IGNORE` statements at the bottom of the schema file,
//! which means they ran exactly once, on the boot that created the file, and never again —
//! and a changed description or `value_type` in the schema would never reach an existing
//! database. Here they are a seeder, so they can run on every deployment, and they are
//! versioned like the policy seed.
//!
//! WHAT IS SEEDED, AND WHAT IS NOT
//! -------------------------------
//! The row's DEFINITION is seeded: `key`, `value_type`, `description`, `is_sensitive`. The
//! row's `value` is user state and is written only when the row is created — the upsert's
//! `DO UPDATE` clause deliberately omits it. Re-running this seeder against a live
//! database must never blank an `api_key`, reset a `selected_provider_id`, or silently
//! switch `ssl_enabled` under a running server. The acceptance test asserts exactly that
//! (`tests/pass_1a_acceptance.rs`): a value a user set survives a second seeding run.
//!
//! DECISION 17 — TWO KEYS ARE LEAVING THIS TABLE
//! ---------------------------------------------
//! `deployment_domain` and `ssl_enabled` are deploy-time configuration, not user state, and
//! decision 17 moves them to config (PORTING_PLAN.md §16.1). They stay in this seeder — and
//! keep their seeded defaults — because they remain updatable from the brain dashboard, and
//! the v2 config layer does not exist yet. When it lands, these two entries are what gets
//! deleted from this list, and a forward migration drops the rows. `api_key` and
//! `selected_provider_id` do NOT migrate out: they are live state.
//!
//! NOT SEEDED, ON PURPOSE
//! ----------------------
//! `schema_version (version) = 1` (`schema.sql:282`). v2's run ledger is Laravel's
//! `migrations` table; a `schema_version` row claiming "1" would say something about the
//! Python runner that is no longer true of this database. The table is still created — the
//! pass 1A schema is a faithful copy of `schema.sql`, and dropping it is a separate forward
//! migration — it is simply left empty.

use laravel::db::{self, seeder};

/// Which seed this seeder converges to, stamped into the row it creates.
pub const SETTINGS_SEED_VERSION: &str = "1.4.1-1";

/// The `settings` key the applied version is recorded under.
pub const SETTINGS_SEED_VERSION_KEY: &str = "settings_seed_version";

/// What one pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Keys the seed defines.
    pub seeded: usize,
    /// Rows created by this pass.
    pub inserted: usize,
    /// Rows whose definition was refreshed; their `value` was left alone.
    pub refreshed: usize,
}

/// One seeded key: `(key, value, value_type, description, is_sensitive)`. `value` is
/// `None` where `schema.sql` inserts the column as NULL — `api_key` and
/// `selected_provider_id` are filled in by the application, never by the seed.
struct SeedSetting {
    key: &'static str,
    value: Option<&'static str>,
    value_type: &'static str,
    description: &'static str,
    is_sensitive: i64,
}

/// The four keys, in the order `backend/schema.sql` inserts them.
const SEED: &[SeedSetting] = &[
    // schema.sql:167 — generated on first startup by the auth layer if absent.
    SeedSetting {
        key: "api_key",
        value: None,
        value_type: "string",
        description: "REST API authentication key (auto-generated on first startup if not set)",
        is_sensitive: 1,
    },
    // schema.sql:170
    SeedSetting {
        key: "selected_provider_id",
        value: None,
        value_type: "int",
        description: "ID of the active LLM provider used for all cognitive jobs",
        is_sensitive: 0,
    },
    // schema.sql:173 — DECISION 17: leaves this table for configuration.
    SeedSetting {
        key: "deployment_domain",
        value: Some(""),
        value_type: "string",
        description: "Public domain this deployment is served from; drives CORS (blank = same-origin only)",
        is_sensitive: 0,
    },
    // schema.sql:176 — DECISION 17: leaves this table for configuration.
    SeedSetting {
        key: "ssl_enabled",
        value: Some("false"),
        value_type: "boolean",
        description: "Serve HTTPS using the uploaded certificate in the secure dir; also drives Secure session cookies",
        is_sensitive: 0,
    },
];

/// Create every seeded key, and refresh every seeded key's definition. Never writes
/// `value` onto a row that already exists, and never touches a key the seed does not name.
///
/// # Errors
/// On a failed statement.
pub async fn apply() -> laravel::Result<Report> {
    let existing = db::query!("SELECT key FROM settings").select().await?;

    let present: Vec<String> = existing
        .iter()
        .map(|row| row.try_get::<String>("key"))
        .collect::<Result<_, _>>()?;

    let mut report = Report {
        seeded: SEED.len(),
        ..Default::default()
    };

    for setting in SEED {
        let key = setting.key;
        let value = setting.value;
        let value_type = setting.value_type;
        let description = setting.description;
        let is_sensitive = setting.is_sensitive;

        // `COALESCE(excluded.value, settings.value)` keeps an existing value even when the
        // seed names one, and the `DO UPDATE` list omits `value` entirely, so a seeded
        // default can never land on a row that already exists.
        let result = db::query!(
            "INSERT INTO settings (key, value, value_type, description, is_sensitive)
                VALUES ({key}, {value}, {value_type}, {description}, {is_sensitive})
             ON CONFLICT (key) DO UPDATE SET
                value_type = excluded.value_type,
                description = excluded.description,
                is_sensitive = excluded.is_sensitive"
        )
        .insert()
        .await?;

        if present.iter().any(|existing| existing == key) {
            report.refreshed += 1;
        } else if result.rows_affected() > 0 {
            report.inserted += 1;
        }
    }

    let key = SETTINGS_SEED_VERSION_KEY;
    let value = SETTINGS_SEED_VERSION;
    let description = "Version of the settings seed this database has converged to";

    db::query!(
        "INSERT INTO settings (key, value, value_type, description, is_sensitive)
            VALUES ({key}, {value}, 'string', {description}, 0)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value"
    )
    .insert()
    .await?;

    Ok(report)
}

/// Seed the default `settings` rows. `db:seed settings`.
#[seeder(without_events)]
pub async fn settings() -> laravel::Result<()> {
    apply().await?;

    Ok(())
}
