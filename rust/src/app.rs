use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::model;

use crate::models::User;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    crate::db::register();

    Application::configure()
        .with_migrations(migrations())
        // Decision 33: production boots seed, not just `db:seed`. The seeders are
        // idempotent — `policy_seed_version` gates the 261 triples — so a boot on an
        // already-seeded DB is a no-op (measured: 261 rows after two runs, not 522).
        //
        // Guarded, not unconditional: laravel-rust runs every `booted` hook before any
        // console command, so seeding on a schema-less DB makes `migrate` itself fail with
        // `no such table: settings` and a fresh install can never bootstrap. Seed only once
        // both tables the seeders write actually exist; a real seeding error still boots
        // hard.
        .booted(|_| async move {
            if crate::db::has_table("settings").await? && crate::db::has_table("policy").await? {
                crate::seeders::database().await?;
            }

            // Capability discovery, v1's `load_capabilities()` singleton
            // (capabilities/__init__.py:14-18). Unconditional and synchronous: it reads five
            // small YAML files and constructs nothing whose seams are missing, so unlike the
            // seeders above it has no schema to wait for. Deliberately NOT spawned onto a task
            // and NOT connected — `connect_all()` is a separate call, because a capability that
            // cannot reach its service must not be able to slow a boot.
            let _registry = crate::capabilities::boot::boot();

            Ok(())
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.api(crate::routes::api);
            routing.routes(crate::routes::pages);
        })
}
