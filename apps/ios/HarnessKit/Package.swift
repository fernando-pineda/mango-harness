// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "HarnessKit",
    platforms: [.iOS(.v26), .macOS(.v26)],
    products: [
        .library(name: "HarnessProtocol", targets: ["HarnessProtocol"]),
        .library(name: "HarnessSync", targets: ["HarnessSync"]),
        .library(name: "HarnessPresentation", targets: ["HarnessPresentation"]),
        .library(name: "HarnessLive", targets: ["HarnessLive"]),
    ],
    targets: [
        .target(name: "HarnessProtocol"),
        .target(name: "HarnessSync", dependencies: ["HarnessProtocol"]),
        .target(name: "HarnessPresentation", dependencies: ["HarnessProtocol"]),
        .target(name: "HarnessLive", dependencies: ["HarnessSync"]),
        .target(name: "HarnessTesting", path: "Tests/HarnessTesting"),
        .testTarget(
            name: "HarnessProtocolTests",
            dependencies: ["HarnessProtocol"],
            resources: [.copy("Contract")]
        ),
        .testTarget(name: "HarnessSyncTests", dependencies: ["HarnessSync", "HarnessTesting"]),
        .testTarget(
            name: "HarnessPresentationTests", dependencies: ["HarnessPresentation"]),
        .testTarget(name: "HarnessLiveTests", dependencies: ["HarnessLive", "HarnessTesting"]),
    ]
)
