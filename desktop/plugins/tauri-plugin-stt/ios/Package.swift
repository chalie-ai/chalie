// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "tauri-plugin-stt",
    platforms: [
        .iOS(.v15),
        .macOS(.v12),
    ],
    products: [
        .library(
            name: "tauri-plugin-stt",
            type: .static,
            targets: ["tauri-plugin-stt"]
        ),
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api"),
        .package(name: "Dictation", path: "../swift"),
    ],
    targets: [
        .target(
            name: "tauri-plugin-stt",
            dependencies: [
                .product(name: "Tauri", package: "Tauri"),
                .product(name: "DictationCore", package: "Dictation"),
            ],
            path: "Sources"
        ),
    ]
)
