mod commands;
mod config;
mod discovery;
mod error;
mod install;
mod server;
mod session;
mod watcher;
mod windows;

use tauri::webview::PageLoadEvent;
use tauri::Manager;
use tauri_plugin_log::{Target, TargetKind};

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir { file_name: None }),
                ])
                .build(),
        )
        .on_page_load(|_webview, payload| match payload.event() {
            PageLoadEvent::Started => log::info!("page load started: {}", payload.url()),
            PageLoadEvent::Finished => log::info!("page loaded: {}", payload.url()),
        })
        .menu(windows::menu)
        .on_menu_event(windows::on_menu_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_setup_state,
            commands::discover_servers,
            commands::resolve_server,
            commands::connect,
            commands::enter_without_credentials,
            commands::auto_connect,
            commands::install_local,
            commands::create_account,
        ])
        .setup(|app| {
            log::info!(
                "config file: {}",
                config::config_path(app.handle())?.display()
            );
            log::info!("log directory: {}", app.path().app_log_dir()?.display());
            app.manage(install::InstallState::default());
            windows::open_main(app.handle())?;
            watcher::install(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
