// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "TacetApp",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "TacetApp", targets: ["TacetApp"])
    ],
    targets: [
        .executableTarget(
            name: "TacetApp",
            path: "Sources/TacetApp",
            swiftSettings: [.swiftLanguageMode(.v6)],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("SwiftUI"),
                .linkedFramework("Network"),
                .linkedFramework("UserNotifications"),
            ]
        )
    ]
)
