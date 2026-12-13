// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Dictation",
    platforms: [
        .iOS(.v15),
        .macOS(.v11),
    ],
    products: [
        .library(name: "Dictation", type: .static, targets: ["DictationCore", "DictationBridge"]),
        .library(name: "DictationCore", targets: ["DictationCore"]),
    ],
    targets: [
        .target(name: "DictationCore", path: "Sources/DictationCore"),
        .target(name: "DictationBridge", dependencies: ["DictationCore"], path: "Sources/DictationBridge"),
    ]
)
