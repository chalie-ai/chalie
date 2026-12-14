mod commands;
mod config;
mod discovery;
mod error;
#[cfg(desktop)]
mod install;
#[cfg(target_os = "ios")]
mod keyboard;
mod server;
mod session;
mod watcher;
mod windows;

use tauri::webview::PageLoadEvent;
use tauri::{Manager, Webview, WebviewWindow};
use tauri_plugin_log::{Target, TargetKind};

fn main_window(webview: &Webview) -> Option<WebviewWindow> {
    if webview.label() != watcher::MAIN_WINDOW {
        return None;
    }
    webview.app_handle().get_webview_window(watcher::MAIN_WINDOW)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir { file_name: None }),
                ])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .on_page_load(|webview, payload| {
            let url = payload.url();
            match payload.event() {
                PageLoadEvent::Started => {
                    log::info!("page load started: {url}");
                    #[cfg(desktop)]
                    if let Some(window) = main_window(webview) {
                        session::page_started(&window, url);
                    }
                }
                PageLoadEvent::Finished => {
                    log::info!("page loaded: {url}");
                    if let Some(window) = main_window(webview) {
                        session::page_loaded(&window, url);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_setup_state,
            commands::discover_servers,
            commands::resolve_server,
            commands::sign_in,
            commands::access_token,
            commands::auto_connect,
            #[cfg(desktop)]
            commands::install_local,
            commands::server_update_status,
            commands::update_server,
            commands::open_server,
        ])
        .setup(|app| {
            log::info!(
                "config file: {}",
                config::config_path(app.handle())?.display()
            );
            log::info!("log directory: {}", app.path().app_log_dir()?.display());
            #[cfg(desktop)]
            app.manage(install::InstallState::default());
            app.manage(session::DeviceOrigins::default());
            app.manage(session::TokenCache::default());
            app.manage(session::SignInOnce::default());
            windows::open_main(app.handle())?;
            watcher::install(app.handle());
            Ok(())
        });

    let builder = builder
        .plugin(tauri_plugin_stt::init())
        .plugin(tauri_plugin_location::init())
        .plugin(tauri_plugin_web_auth::init());

    #[cfg(desktop)]
    let builder = builder
        .menu(windows::menu)
        .on_menu_event(windows::on_menu_event);

    builder
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}