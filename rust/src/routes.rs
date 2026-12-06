//! The whole wire surface, in one table. v1: `backend/api/routes.py`.
//!
//! Measured at base `cf9fa264`, not from a working tree:
//!
//! | v1 source | count |
//! |---|---|
//! | `ROUTES` entries (`grep -c '^    [A-Z][A-Za-z]*(' backend/api/routes.py`) | **51** = 12 `Endpoint` + 39 `Action` |
//! | distinct slugs | **19** |
//! | handler methods implemented (`grep -Ec '^    def (get_all\|get\|post|delete)\(' api/{endpoints,actions}`) | **82** = 33 + 49 |
//! | `user_auth.py` routes | **4** |
//! | `system.py` routes on `system_ns` | **9** URI rules, **11** methods |
//! | `system.py` routes on `health_ns` (`path="/"`, outside `/api`) | **3** URI rules, **4** methods |
//! | `__init__.py::_register_static_routes` | **9** GET rules |
//!
//! `Endpoint(slug)` generates `/api/{slug}/all` + `/api/{slug}/<string:id>`;
//! `Action(slug, verb)` generates `/api/{slug}/{verb}` + `/api/{slug}/{verb}/<id>`.
//! v1 registers GET, POST, PUT and DELETE on every rule it generates — 408 method
//! registrations, of which 82 are implemented and the rest answer its enveloped
//! 405 — and both rules of an action differ only by whether the id is present,
//! the id-less one being dispatched the create sentinel `-1`. So each of those
//! pairs is ONE Rust route here: `/{verb}/{id?}`, where `Params(None)` is v1's
//! `"-1"`. `route:list` counts that as one route, not two
//! (`laravel-rust-http-0.2.0/src/routing/router.rs:56-58`).
//!
//! What is deliberately NOT mounted, and why it is not a gap:
//!
//!   * v1's 326 unimplemented method registrations. They exist only to answer
//!     `405 {"success": false, "error": "Method not allowed"}`. The router
//!     answers 405 for a known URI with an unknown method on its own; only the
//!     body differs, and the body is what `http/envelope.rs` is about.
//!   * v1's three trailing-slash redirects (`/brain` → `/brain/`, `/login`,
//!     `/on-boarding`, all `301`). See the UNPORTABLE note in `http/spa.rs`
//!     below and in the group itself.
//!
//! Grouping follows v1's `ROUTES` tuple: one block per slug, in the table's
//! order, `Endpoint` handlers before `Action` handlers.

use crate::http::{actions, auth, endpoints, gate, health, spa, system};
use laravel::auth::Authenticate;
use laravel::prelude::*;

/// Mount every route. Registered from `src/app.rs` through `routing.routes`.
pub fn routes(route: &mut Router) {
    // ── /api — the 51 mounted controllers, `user_auth`, and `system_ns` ──────
    //
    // One gate for the whole prefix (decision 37): v1 decorates 408 generated
    // methods individually with `@require_auth` or `@require_session`. Both map
    // to `Authenticate` until the bearer/wrapper guard exists — see
    // `http/gate.rs`. `cookie_only_methods`, which today separates the two, is
    // a per-handler rule and returns with that guard.
    route
        .prefix("/api")
        .middleware(gate::gated())
        .group(|route| {
            // v1 `AgentsEndpoint("agents")` — `get_all` only.
            route.prefix("/agents").group(|route| {
                route.get("/all", endpoints::agents::all);
            });

            // v1 `AsksDismiss`, `AsksOpen`, `AsksReply` — all `id_type = int`.
            route.prefix("/asks").group(|route| {
                route.post("/dismiss/{id?}", actions::asks::dismiss);
                route.get("/open/{id?}", actions::asks::open);
                route.post("/reply/{id?}", actions::asks::reply);
            });

            // v1 `BrowserHistory`, `BrowserNavigate`, `BrowserProceed`, `BrowserTabs`.
            route.prefix("/browser").group(|route| {
                route.post("/history/{id?}", actions::browser::history);
                route.post("/navigate/{id?}", actions::browser::navigate);
                route.post("/proceed/{id?}", actions::browser::proceed);
                route.get("/tabs/{id?}", actions::browser::tabs_get);
                route.post("/tabs/{id?}", actions::browser::tabs_post);
                route.delete("/tabs/{id?}", actions::browser::tabs_delete);
            });

            // v1 `CapabilitiesEndpoint("capabilities")` + `CapabilitiesDisconnect`,
            // `CapabilitiesSetup`, `CapabilitiesStatus`. Same slug, two bases: the
            // `/all` and `/{id}` rules come from the Endpoint, the three verb rules
            // from the Actions, and `/status` never shadows `/{id}` because a fixed
            // segment outranks a parameter (`routing.md`, "Route parameters").
            route.prefix("/capabilities").group(|route| {
                route.get("/all", endpoints::capabilities::all);
                route.get("/{id}", endpoints::capabilities::show);
                route.post("/disconnect/{id?}", actions::capabilities::disconnect);
                route.post("/setup/{id?}", actions::capabilities::setup);
                route.get("/status/{id?}", actions::capabilities::status);
            });

            // v1 `FilesPreview("files", "preview")` — the one action with
            // `id_converter = "path"`, so the id keeps its slashes. A wildcard
            // cannot be optional, hence the sentinel rule beside it.
            route.prefix("/files").group(|route| {
                route.get("/preview/{*path}", actions::files::preview);
                route.get("/preview", actions::files::preview_root);
            });

            // v1 `Lists("lists")` + `ListItems("lists", "items")` — nested resource.
            route.prefix("/lists").group(|route| {
                route.get("/all", endpoints::lists::all);
                route.get("/{id}", endpoints::lists::show);
                route.post("/{id}", endpoints::lists::store);
                route.delete("/{id}", endpoints::lists::destroy);
                route.get("/items/{id?}", actions::lists::items_get);
                route.post("/items/{id?}", actions::lists::items_post);
                route.delete("/items/{id?}", actions::lists::items_delete);
            });

            // v1 `McpClients("mcp-clients")` — no `get` — plus `McpDiscoverable`,
            // `McpTest`, `McpTools`.
            route.prefix("/mcp-clients").group(|route| {
                route.get("/all", endpoints::mcp_clients::all);
                route.post("/{id}", endpoints::mcp_clients::store);
                route.delete("/{id}", endpoints::mcp_clients::destroy);
                route.get("/discoverable/{id?}", actions::mcp_clients::discoverable);
                route.post("/test/{id?}", actions::mcp_clients::test);
                route.get("/tools/{id?}", actions::mcp_clients::tools);
            });

            // v1 `McpSettingsEndpoint("mcp-server")` — a singleton behind the CRUD
            // contract, so `all` is the record and `POST /{id}` is the only write.
            route.prefix("/mcp-server").group(|route| {
                route.get("/all", endpoints::mcp_settings::all);
                route.post("/{id}", endpoints::mcp_settings::store);
            });

            // v1 `MemorySearch("memory", "search")`.
            route.prefix("/memory").group(|route| {
                route.get("/search/{id?}", actions::memory::search);
            });

            // v1 `PoliciesEndpoint("policies")` — no `get`, no `delete` — plus
            // `BlockedAction` and `ResetAction`.
            route.prefix("/policies").group(|route| {
                route.get("/all", endpoints::policies::all);
                route.post("/{id}", endpoints::policies::store);
                route.get("/blocked/{id?}", actions::policies::blocked_get);
                route.delete("/blocked/{id?}", actions::policies::blocked_delete);
                route.post("/reset/{id?}", actions::policies::reset);
            });

            // v1 `Projects("projects")` — no `get`, no `delete`.
            route.prefix("/projects").group(|route| {
                route.get("/all", endpoints::projects::all);
                route.post("/{id}", endpoints::projects::store);
            });

            // v1 `Providers("providers")` + the seven provider actions. The five
            // fixed verb segments outrank the Endpoint's `/{id}` for the same verb.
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

            // v1 `Scheduler("scheduler")` + `SchedulerTurns("scheduler", "turns")`.
            route.prefix("/scheduler").group(|route| {
                route.get("/all", endpoints::scheduler::all);
                route.get("/{id}", endpoints::scheduler::show);
                route.post("/{id}", endpoints::scheduler::store);
                route.delete("/{id}", endpoints::scheduler::destroy);
                route.get("/turns/{id?}", actions::scheduler::turns);
            });

            // v1 `PersonalityAction("settings", "personality")` — the slug has no
            // Endpoint, so `/api/settings` has no `/all`.
            route.prefix("/settings").group(|route| {
                route.get("/personality/{id?}", actions::settings::personality_get);
                route.post("/personality/{id?}", actions::settings::personality_post);
            });

            // v1 `SnapshotExportAction`, `SnapshotImportAction`.
            route.prefix("/snapshot").group(|route| {
                route.post("/export/{id?}", actions::snapshot::export);
                route.post("/import/{id?}", actions::snapshot::import);
            });

            // v1 `ThreadsEndpoint("threads")` + the seven thread actions — the
            // densest slug on the surface.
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
                route.get("/settings/{id?}", actions::threads::settings_get);
                route.post("/settings/{id?}", actions::threads::settings_post);
            });

            // v1 `ToolCallsEndpoint("tool-calls")` — `get` only, no listing.
            route.prefix("/tool-calls").group(|route| {
                route.get("/{id}", endpoints::tool_calls::show);
            });

            // v1 `VoiceHealthAction`, `VoiceTranscribeAction`, `VoiceTranscriptAction`.
            route.prefix("/voice").group(|route| {
                route.get("/health/{id?}", actions::voice::health);
                route.post("/transcribe/{id?}", actions::voice::transcribe);
                route.get("/transcript/{id?}", actions::voice::transcript);
            });

            // v1 `WrappersEndpoint("wrappers")` — `POST` is cookie-only
            // (`cookie_only_methods = {"post"}`) so a wrapper cannot mint tokens.
            route.prefix("/wrappers").group(|route| {
                route.get("/all", endpoints::wrappers::all);
                route.get("/{id}", endpoints::wrappers::show);
                route.post("/{id}", endpoints::wrappers::store);
                route.delete("/{id}", endpoints::wrappers::destroy);
            });

            // v1 `user_auth.py`, 4 rules. Only `logout` is decorated — `@require_auth`
            // once, on `LogoutResource`. The three bootstrapping routes have to be
            // reachable by a guest, so they opt out of the group's gate.
            route.prefix("/auth").group(|route| {
                route
                    .get("/status", auth::status)
                    .without_middleware::<Authenticate>();
                route
                    .post("/register", auth::register)
                    .without_middleware::<Authenticate>();
                route
                    .post("/login", auth::login)
                    .without_middleware::<Authenticate>();
                route.post("/logout", auth::logout);
            });

            // v1 `system.py` on `system_ns` (`path="/api/system"`): 9 URI rules,
            // 11 methods, every one `@require_session`.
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

    // ── health_ns — `system.py:48`, `path="/"`, so NOT under /api ───────────
    // v1's liveness and readiness probes carry no decorator; `POST /health`
    // carries `@require_auth` and `GET /metrics` `@require_session`.
    route.get("/health", health::health);
    route.get("/ready", health::ready);
    route.middleware(gate::gated()).group(|route| {
        route.post("/health", health::health_post);
        route.get("/metrics", health::metrics);
    });

    // ── the SPA mounts — `__init__.py::_register_static_routes`, 9 GET rules ─
    //
    // UNPORTABLE: 3 of v1's 9 rules are `/brain`, `/login` and `/on-boarding`,
    // each a bare `redirect('/…/', code=301)`. This router ignores a request's
    // trailing slash (`router.rs:45-46`), so `/brain` and `/brain/` are the same
    // URI and cannot be registered as two routes — the check at startup fails
    // the application if two routes share a method and URI (`router.rs:59-61`).
    // The slash-less spellings therefore answer the index document with a 200
    // instead of a 301. Six rules carry all nine of v1's paths.
    //
    // `/brain/` and its subtree are `validate_session(request)` + a redirect to
    // `/login/?next=…` in v1, i.e. the same gate as the API but with an HTML
    // redirect rather than a 401. `Authenticate` does exactly that: it sends a
    // browser that does not `expects_json()` to the handler marked
    // `#[laravel::auth::page(login)]` and remembers the intended URL. That mark
    // does not exist yet, so the gate 401s instead of redirecting until pass 3
    // registers the login page.
    route.get("/login", spa::login_index);
    route.get("/on-boarding", spa::onboarding_index);
    route.get("/", spa::interface_index);
    route.middleware(gate::gated()).group(|route| {
        route.get("/brain", spa::brain_index);
        route.get("/brain/{*path}", spa::brain_static);
    });
    // v1 registers its catch-all last so it never wins a real path. This router
    // ranks a fixed segment above a parameter and a parameter above a wildcard,
    // so registration order is not what protects the API surface — the `/api`
    // branch inside `interface_static` is, and it is implemented.
    route.get("/{*path}", spa::interface_static);
}
