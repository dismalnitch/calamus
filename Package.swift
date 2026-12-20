// swift-tools-version: 6.2
// CalamusKit: the Calamus editor for Apple platforms. Its views adapt
// UIKit's and AppKit's text input to Calamus and draw what it sets.
//
// The package carries no compiled Rust: the host app links calamus-ffi
// (ffi/) into its own Rust library, from the same revision as this package.
// The bridge's Swift and C declarations come from scripts/bindings.sh.
import PackageDescription

let package = Package(
    name: "CalamusKit",
    platforms: [.iOS(.v26), .macOS(.v26)],
    products: [
        .library(name: "CalamusKit", targets: ["CalamusKit"]),
        // The bridge alone: for a host's own generated Swift, whose calls
        // take or give Calamus's types (an open text, CalamusText).
        .library(name: "CalamusFFI", targets: ["CalamusFFI"]),
    ],
    targets: [
        // The bridge's C declarations, as a module.
        .target(name: "calamus_ffiFFI", path: "apple/Sources/calamus_ffiFFI"),
        // The bridge's generated Swift: CalamusEditor, EditorFont and their types.
        .target(
            name: "CalamusFFI",
            dependencies: ["calamus_ffiFFI"],
            path: "apple/Sources/CalamusFFI",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // The views.
        .target(
            name: "CalamusKit",
            dependencies: ["CalamusFFI"],
            path: "apple/Sources/CalamusKit",
            // Calamus's own fonts (copies of fonts/), so a host bundles none.
            resources: [.copy("Fonts")],
            swiftSettings: [
                .defaultIsolation(MainActor.self),
                .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
                .enableUpcomingFeature("InferIsolatedConformances"),
            ]
        ),
    ]
)
