use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::model;

use crate::models::User;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    crate::db::register();

    Application::configure()
        .with_migrations(migrations())
        // Decision 33: production boots seed, not just `db:seed`. Idempotence is
        // structural, not versioned: `apply()` upserts against the
        // UNIQUE (channel, permission) key (migration 2026_12_02_000200:79, applied at
        // seeders/policy.rs:328), so a boot on an already-seeded DB rewrites the same
        // 261 rows instead of doubling them. `policy_seed_version` records which asset
        // the DB converged to — nothing reads it (measured: no use outside the seeder).
        //
        // 261, where the shipped 1.4.5 asset carries 267. The six absent rows are
        // `rotate` and `zoom` across chat / external_agent / subconscious, and neither
        // tool is ported. `GET /api/policies` pages this table straight to the client,
        // so seeding them would list two phantom tools — a user-visible call, and it
        // waits for Dylan.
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
