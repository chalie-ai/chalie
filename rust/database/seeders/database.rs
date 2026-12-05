//! The default seeder, run by `db:seed` and by `migrate:fresh --seed`.
//!
//! It calls each seed's `apply()` rather than the `#[seeder]` wrappers on purpose:
//! `laravel::db::__seed` memoises a `#[seeder]` by name within one seeding run, so
//! calling the wrappers from here would make `db:seed policy` inside the same run a
//! no-op. `apply()` is a plain async function and always does the work.
//!
//! Order: `settings` first, because the policy seed stamps its own version into the
//! `settings` table it has just created the rows of.

use laravel::db::seeder;

/// Seeds every table Chalie ships with default rows.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let settings = super::settings::apply().await?;
    let policy = super::policy::apply().await?;

    let _ = (settings, policy);

    Ok(())
}
