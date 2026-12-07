use laravel::config::cache::Cache;
use laravel::config::{self, Env};

const SHARED_STORE: &str = "database";

#[config::section]
fn cache(env: &Env) -> Cache {
    let mut cache = Cache::from_env(env);

    if env.get::<String>("CACHE_STORE").is_none() {
        cache.default = SHARED_STORE.to_owned();
    }

    cache
}
