use laravel::Application;
use laravel::foundation::ApplicationBuilder;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    crate::db::register();

    Application::configure()
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.routes(crate::routes::routes);
        })
}
