// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "QuotaKite",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "QuotaKite",
            resources: [
                .copy("../../Resources/AppIcon.icns"),
                // Link the parent so SwiftPM copies the actual icon directory into the bundle.
                .copy("../../Resources/Shared/ProviderIcons"),
                .copy("../../Resources/Shared/opencode-switch.mjs"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .testTarget(name: "QuotaKiteTests", dependencies: ["QuotaKite"], swiftSettings: [.swiftLanguageMode(.v5)]),
    ]
)
