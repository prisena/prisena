// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "PrisenaNativeDemo",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .executable(
            name: "PrisenaNativeDemo",
            targets: ["PrisenaNativeDemo"]
        )
    ],
    dependencies: [
        .package(
            url: "https://github.com/almonk/bonsplit.git",
            exact: "1.1.1"
        )
    ],
    targets: [
        .executableTarget(
            name: "PrisenaNativeDemo",
            dependencies: [
                .product(name: "Bonsplit", package: "bonsplit")
            ]
        )
    ]
)
