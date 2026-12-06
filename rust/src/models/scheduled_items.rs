//! `scheduled_items` — one cron schedule (`2026_12_02_000500_create_product_tables.rs:23`).
//! v1: `backend/models/scheduled_item.py` (185 lines, 6 raw-SQL statements).
//!
//! THE ID IS ALSO A THREAD ID, AND AUTOINCREMENT IS WHAT MAKES THAT SAFE
//! ---------------------------------------------------------------------
//! `id INTEGER PRIMARY KEY AUTOINCREMENT` is also the fired thread's `turn_id` on the
//! `schedule` channel (DDL comment): a cancelled schedule's id is never reissued, so a
//! dead thread can never be re-entered. `KeySource::Database`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:307`) leaves that assignment to SQLite,
//! which is exactly right here — nothing may supply it.
//!
//! THE FIVE CRON FIELDS ARE STRINGS, `enabled` IS A BOOLEAN
//! --------------------------------------------------------
//! `'*'`, `'N'`, `'N-M'`, `'*/S'`, `'N-M/S'` and comma-unions — parsed by
//! `services/cron_schedule.py`, and no `CHECK` on any of them, so all five stay `String`
//! with `#[default] '*'`. `enabled` is `INTEGER NOT NULL DEFAULT 1` (a paused series, not a
//! deleted one) and has no `CHECK`, so it is a `bool`.
//!
//! `start_at` is `TEXT NOT NULL` with NO default — the UTC activation floor, and v1 makes
//! the caller pass it (`scheduled_item.py:57,120`) — so it is required by `create!`.
//! `created_by_session` and `channel` are nullable audit columns; the DDL says the fire
//! always runs on the `schedule` channel regardless, so `channel` is not a route.
//!
//! `scheduled_items_vec` over `message` is a `vec0` virtual table, not a model.

use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "scheduled_items")]
pub struct ScheduledItem {
    /// Also the fired thread's `turn_id`; AUTOINCREMENT keeps it from ever being reused.
    pub id: i64,
    pub message: String,
    pub start_at: Timestamp,
    #[default]
    pub cron_minute: String,
    #[default]
    pub cron_hour: String,
    #[default]
    pub cron_dom: String,
    #[default]
    pub cron_month: String,
    #[default]
    pub cron_dow: String,
    #[default]
    pub enabled: bool,
    pub channel: Option<String>,
    pub created_by_session: Option<String>,
    pub created_at: Timestamp,
}
