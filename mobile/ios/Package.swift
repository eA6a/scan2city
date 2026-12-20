// swift-tools-version:5.9
// MapLibre Native (iOS) layer for MPT3D tilesets. MptCore.xcframework is the shared Rust core,
// built on a Mac with `npm run mobile:ios` (see ../README.md).
import PackageDescription

let package = Package(
    name: "MPTMapLibre",
    platforms: [.iOS(.v15)],
    products: [
        .library(name: "MPTMapLibre", targets: ["MPTMapLibre"]),
    ],
    dependencies: [
        // Pinned: the Metal custom layer API (MLNCustomStyleLayer.renderEncoder) must match.
        .package(url: "https://github.com/maplibre/maplibre-gl-native-distribution", exact: "6.2.0"),
    ],
    targets: [
        .binaryTarget(name: "MptCore", path: "MptCore.xcframework"),
        .target(
            name: "MPTMapLibre",
            dependencies: [
                "MptCore",
                .product(name: "MapLibre", package: "maplibre-gl-native-distribution"),
            ],
            resources: [.process("Shaders")]
        ),
    ]
)
