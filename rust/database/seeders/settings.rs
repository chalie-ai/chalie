use laravel::db::{self, seeder};

pub const SETTINGS_SEED_VERSION: &str = "1.4.1-1";

pub const SETTINGS_SEED_VERSION_KEY: &str = "settings_seed_version";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub seeded: usize,
    pub inserted: usize,
    pub refreshed: usize,
}

struct SeedSetting {
    key: &'static str,
    value: Option<&'static str>,
    value_type: &'static str,
    description: &'static str,
    is_sensitive: i64,
}

const SEED: &[SeedSetting] = &[
    SeedSetting {
        key: "api_key",
        value: None,
        value_type: "string",
        description: "REST API authentication key (auto-generated on first startup if not set)",
        is_sensitive: 1,
    },
    SeedSetting {
        key: "selected_provider_id",
        value: None,
        value_type: "int",
        description: "ID of the active LLM provider used for all cognitive jobs",
        is_sensitive: 0,
    },
    SeedSetting {
        key: "deployment_domain",
        value: Some(""),
        value_type: "string",
        description: "Public domain this deployment is served from; drives CORS (blank = same-origin only)",
        is_sensitive: 0,
    },
    SeedSetting {
        key: "ssl_enabled",
        value: Some("false"),
        value_type: "boolean",
        description: "Serve HTTPS using the uploaded certificate in the secure dir; also drives Secure session cookies",
        is_sensitive: 0,
    },
];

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

#[seeder(without_events)]
pub async fn settings() -> laravel::Result<()> {
    apply().await?;

    Ok(())
}
