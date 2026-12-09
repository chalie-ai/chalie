use crate::http::{actions, auth, endpoints, gate, health, spa, system};
use laravel::prelude::*;

pub fn api(route: &mut Router) {
    route.middleware(gate::gated()).group(|route| {
        route.prefix("/agents").group(|route| {
            route.get("/all", endpoints::agents::all);
        });

        route.prefix("/artifacts").group(|route| {
            route.get("/all", endpoints::artifacts::all);
            route.post("/{id}", endpoints::artifacts::store);
            route.delete("/{id}", endpoints::artifacts::destroy);
        });

        route.prefix("/asks").group(|route| {
            route.post("/dismiss/{id?}", actions::asks::dismiss);
            route.get("/open/{id?}", actions::asks::open);
            route.post("/reply/{id?}", actions::asks::reply);
        });

        route.prefix("/browser").group(|route| {
            route.post("/history/{id?}", actions::browser::history);
            route.post("/navigate/{id?}", actions::browser::navigate);
            route.post("/proceed/{id?}", actions::browser::proceed);
            route.get("/tabs/{id?}", actions::browser::tabs_get);
            route.post("/tabs/{id?}", actions::browser::tabs_post);
            route.delete("/tabs/{id?}", actions::browser::tabs_delete);
        });

        route.prefix("/capabilities").group(|route| {
            route.get("/all", endpoints::capabilities::all);
            route.get("/{id}", endpoints::capabilities::show);
            route.post("/disconnect/{id?}", actions::capabilities::disconnect);
            route.post("/setup/{id?}", actions::capabilities::setup);
            route.get("/status/{id?}", actions::capabilities::status);
        });

        route.prefix("/files").group(|route| {
            route.get("/preview/{*path}", actions::files::preview);
            route.get("/preview", actions::files::preview_root);
        });

        route.prefix("/lists").group(|route| {
            route.get("/all", endpoints::lists::all);
            route.get("/{id}", endpoints::lists::show);
            route.post("/{id}", endpoints::lists::store);
            route.delete("/{id}", endpoints::lists::destroy);
            route.get("/items/{id?}", actions::lists::items_get);
            route.post("/items/{id?}", actions::lists::items_post);
            route.delete("/items/{id?}", actions::lists::items_delete);
        });

        route.prefix("/mcp-clients").group(|route| {
            route.get("/all", endpoints::mcp_clients::all);
            route.post("/{id}", endpoints::mcp_clients::store);
            route.delete("/{id}", endpoints::mcp_clients::destroy);
            route.get("/discoverable/{id?}", actions::mcp_clients::discoverable);
            route.post("/test/{id?}", actions::mcp_clients::test);
            route.get("/tools/{id?}", actions::mcp_clients::tools);
        });

        route.prefix("/mcp-server").group(|route| {
            route.get("/all", endpoints::mcp_settings::all);
            route.post("/{id}", endpoints::mcp_settings::store);
        });

        route.prefix("/policies").group(|route| {
            route.get("/all", endpoints::policies::all);
            route.post("/{id}", endpoints::policies::store);
            route.get("/blocked/{id?}", actions::policies::blocked_get);
            route.delete("/blocked/{id?}", actions::policies::blocked_delete);
            route.post("/reset/{id?}", actions::policies::reset);
        });

        route.prefix("/projects").group(|route| {
            route.get("/all", endpoints::projects::all);
            route.get("/{id}", endpoints::projects::show);
            route.post("/{id}", endpoints::projects::store);
        });

        route.prefix("/providers").group(|route| {
            route.get("/all", endpoints::providers::all);
            route.get("/{id}", endpoints::providers::show);
            route.post("/{id}", endpoints::providers::store);
            route.delete("/{id}", endpoints::providers::destroy);
            route.get("/api-key/{id?}", actions::providers::api_key);
            route.get("/catalog/{id?}", actions::providers::catalog);
            route.get("/delegate/{id?}", actions::providers::delegate_get);
            route.post("/delegate/{id?}", actions::providers::delegate_post);
            route.post("/list-models/{id?}", actions::providers::list_models);
            route.get("/selected/{id?}", actions::providers::selected_get);
            route.post("/selected/{id?}", actions::providers::selected_post);
            route.post("/test/{id?}", actions::providers::test);
            route.get("/vision/{id?}", actions::providers::vision_get);
            route.post("/vision/{id?}", actions::providers::vision_post);
        });

        route.prefix("/scheduler").group(|route| {
            route.get("/all", endpoints::scheduler::all);
            route.get("/{id}", endpoints::scheduler::show);
            route.post("/{id}", endpoints::scheduler::store);
            route.delete("/{id}", endpoints::scheduler::destroy);
            route.get("/turns/{id?}", actions::scheduler::turns);
        });

        route.prefix("/settings").group(|route| {
            route.get("/personality/{id?}", actions::settings::personality_get);
            route.post("/personality/{id?}", actions::settings::personality_post);
            route.get("/auto-archive/{id?}", actions::settings::auto_archive_get);
            route.post("/auto-archive/{id?}", actions::settings::auto_archive_post);
        });

        route.prefix("/snapshot").group(|route| {
            route.post("/export/{id?}", actions::snapshot::export);
            route.post("/import/{id?}", actions::snapshot::import);
        });

        route.prefix("/threads").group(|route| {
            route.get("/all", endpoints::threads::all);
            route.get("/{id}", endpoints::threads::show);
            route.post("/{id}", endpoints::threads::send);
            route.delete("/{id}", endpoints::threads::stop);
            route.post("/archive/{id?}", actions::threads::archive);
            route.get("/batch/{id?}", actions::threads::batch);
            route.post("/project/{id?}", actions::threads::project);
            route.get("/queue/{id?}", actions::threads::queue);
            route.post("/read/{id?}", actions::threads::read);
            route.post("/rename/{id?}", actions::threads::rename);
            route.post("/edit/{id?}", actions::threads::edit);
            route.get("/settings/{id?}", actions::threads::settings_get);
            route.post("/settings/{id?}", actions::threads::settings_post);
        });

        route.prefix("/tool-calls").group(|route| {
            route.get("/{id}", endpoints::tool_calls::show);
        });

        // v1 tip adds the turn resource (`api/routes.py`, `TurnsEndpoint`): one turn
        // of a thread, read on its own, with `?fields=` narrowing the tool-call
        // arguments its chips carry.
        route.prefix("/turns").group(|route| {
            route.get("/{id}", endpoints::turns::show);
        });

        route.prefix("/voice").group(|route| {
            route.get("/health/{id?}", actions::voice::health);
            route.post("/transcribe/{id?}", actions::voice::transcribe);
            route.get("/transcript/{id?}", actions::voice::transcript);
        });

        route.prefix("/wrappers").group(|route| {
            route.get("/all", endpoints::wrappers::all);
            route.get("/{id}", endpoints::wrappers::show);
            route.post("/{id}", endpoints::wrappers::store);
            route.delete("/{id}", endpoints::wrappers::destroy);
        });

        route.prefix("/auth").group(|route| {
            route
                .get("/status", auth::status)
                .without_middleware::<gate::Gate>();
            route
                .post("/register", auth::register)
                .without_middleware::<gate::Gate>();
            route
                .post("/login", auth::login)
                .without_middleware::<gate::Gate>();
            route.post("/logout", auth::logout);
        });

        route.prefix("/system").group(|route| {
            route.get("/status", system::status);
            route.get("/observability/records", system::records);
            route.get("/observability/tools", system::tools);
            route.get("/observability/token-usage", system::token_usage);
            route.get("/observability/world-state", system::world_state);
            route.get("/observability/write-queue", system::write_queue);
            route.get("/observability/errors", system::errors);
            route.get("/settings/{key}", system::setting_get);
            route.put("/settings/{key}", system::setting_put);
            route.get("/network", system::network_get);
            route.put("/network", system::network_put);
        });
    });
}

pub fn pages(route: &mut Router) {
    route.get("/health", health::health);
    route.get("/ready", health::ready);
    route.middleware(gate::gated()).group(|route| {
        route.post("/health", health::health_post);
        route.get("/metrics", health::metrics);
    });

    route.get("/login", spa::login_index);
    route.get("/on-boarding", spa::onboarding_index);
    route.get("/", spa::interface_index);
    route.middleware(gate::page()).group(|route| {
        route.get("/brain", spa::brain_index);
        route.get("/brain/{*path}", spa::brain_static);
    });
    route.get("/{*path}", spa::interface_static);
}
