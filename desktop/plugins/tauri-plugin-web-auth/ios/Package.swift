// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "tauri-plugin-web-auth",
    platforms: [
        .iOS(.v15),
    ],
    products: [
        .library(
            name: "tauri-plugin-web-auth",
            type: .static,
            targets: ["tauri-plugin-web-auth"]
        ),
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api"),
    ],
    targets: [
        .target(
            name: "tauri-plugin-web-auth",
            dependencies: [
                .product(name: "Tauri", package: "Tauri"),
            ],
            path: "Sources"
        ),
    ]
)
