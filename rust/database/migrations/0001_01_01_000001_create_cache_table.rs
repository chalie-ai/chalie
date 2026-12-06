//! Laravel's `database` cache store: `cache` + `cache_locks`.
//!
//! Decision 40 picks this store over `memory` and `redis`: the scheduler runs a
//! fresh `schedule:run` process every minute, so `without_overlapping`,
//! `on_one_runner` and the graceful-stop signal all need a store every process
//! shares, and 0.2.0 ships no file store. Redis is out — the framework provides
//! only a client, and nothing may be installed alongside Chalie.
//!
//! Expired rows are pruned automatically roughly hourly; `cache:prune` forces it.

laravel::cache::tables!();
