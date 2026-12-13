// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "tauri-plugin-location",
    platforms: [
        .iOS(.v15),
    ],
    products: [
        .library(
            name: "tauri-plugin-location",
            type: .static,
            targets: ["tauri-plugin-location"]
        ),
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api"),
    ],
    targets: [
        .target(
            name: "tauri-plugin-location",
            dependencies: [
                .product(name: "Tauri", package: "Tauri"),
            ],
            path: "Sources"
        ),
    ]
)
