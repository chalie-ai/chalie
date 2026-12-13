const COMMANDS: &[&str] = &["start", "stop"];

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=swift/Sources");
        swift_rs::SwiftLinker::new("12.0")
            .with_package("Dictation", "swift")
            .link();
    }
    tauri_plugin::Builder::new(COMMANDS).ios_path("ios").build();
}
