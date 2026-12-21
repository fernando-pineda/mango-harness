// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "HarnessKit",
    platforms: [.iOS(.v26), .macOS(.v26)],
    products: [
        .library(name: "HarnessProtocol", targets: ["HarnessProtocol"]),
        .library(name: "HarnessSync", targets: ["HarnessSync"]),
    ],
    targets: [
        .target(name: "HarnessProtocol"),
        .target(name: "HarnessSync", dependencies: ["HarnessProtocol"]),
        .testTarget(
            name: "HarnessProtocolTests",
            dependencies: ["HarnessProtocol"],
            resources: [.copy("Contract")]
        ),
        .testTarget(name: "HarnessSyncTests", dependencies: ["HarnessSync"]),
    ]
)
