mod commands;
mod config;
#[cfg(target_os = "ios")]
mod cookies;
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
use tauri::Manager;
use tauri_plugin_log::{Target, TargetKind};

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
        .on_page_load(|_webview, payload| match payload.event() {
            PageLoadEvent::Started => log::info!("page load started: {}", payload.url()),
            PageLoadEvent::Finished => log::info!("page loaded: {}", payload.url()),
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_setup_state,
            commands::discover_servers,
            commands::resolve_server,
            commands::connect,
            commands::enter_without_credentials,
            commands::auto_connect,
            #[cfg(desktop)]
            commands::install_local,
            commands::create_account,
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
            #[cfg(target_os = "ios")]
            app.manage(session::DeviceOrigins::default());
            windows::open_main(app.handle())?;
            watcher::install(app.handle());
            Ok(())
        });

    #[cfg(target_os = "ios")]
    let builder = builder
        .plugin(tauri_plugin_stt::init())
        .plugin(tauri_plugin_location::init());

    #[cfg(desktop)]
    let builder = builder
        .menu(windows::menu)
        .on_menu_event(windows::on_menu_event);

    builder
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
