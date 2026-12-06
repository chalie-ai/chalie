use laravel::config::Env;
use laravel::config::database::{ConnectionConfig, Database};

pub const CONNECTION: &str = "sqlite";

pub const DEFAULT_DATABASE: &str = "storage/app/chalie.sqlite";

pub const DATABASE_ENV: &str = "CHALIE_DATABASE";

#[laravel::config::section]
fn database(env: &Env) -> Database {
    let mut database = Database {
        default: env
            .get::<String>("DB_CONNECTION")
            .unwrap_or_else(|| CONNECTION.to_owned()),
        ..Default::default()
    };

    let path = env
        .get::<String>(DATABASE_ENV)
        .unwrap_or_else(|| DEFAULT_DATABASE.to_owned());

    let url = format!("sqlite://{path}?mode=rwc&journal_mode=wal&busy_timeout=5000");

    database.add_connection(CONNECTION, ConnectionConfig::new(url));

    database.apply_env(env);

    database
}
