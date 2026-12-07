use std::time::Duration;

use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};

const SESSION_COOKIE: &str = "chalie_session";

const SESSION_DAYS: u64 = 30;

#[config::section]
fn session(env: &Env) -> Session {
    let mut session = Session::from_env(env);

    if env.get::<String>("SESSION_COOKIE").is_none() {
        session.cookie = SESSION_COOKIE.to_owned();
    }

    if env.get::<String>("SESSION_DRIVER").is_none() {
        session.driver = Driver::Database;
    }

    if env.get::<String>("SESSION_LIFETIME").is_none() {
        session.lifetime = Duration::from_secs(SESSION_DAYS * 24 * 60 * 60).into();
    }

    session
}
