use std::fs;
use std::path::Path;

fn main() {
    let version_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../VERSION");
    println!("cargo:rerun-if-changed={}", version_file.display());
    let version = fs::read_to_string(&version_file)
        .unwrap_or_else(|e| panic!("{} could not be read: {e}", version_file.display()));
    let version = version.trim();
    assert!(!version.is_empty(), "{} is empty", version_file.display());
    println!("cargo:rustc-env=CHALIE_MIN_SERVER_VERSION={version}");
    let attributes = tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "get_setup_state",
        "discover_servers",
        "resolve_server",
        "sign_in",
        "auto_connect",
        "install_local",
        "server_update_status",
        "update_server",
        "open_server",
        "access_token",
    ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
