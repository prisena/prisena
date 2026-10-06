fn main() {
    println!(
        "cargo:rustc-env=PRISENA_CAPTURE_PROFILE={}",
        std::env::var("PROFILE").unwrap_or_default()
    );
    // `bun run app:build` bundles the application with the Tauri CLI; the one
    // Worker binary is a sidecar declared only by `tauri.bundle.conf.json`, so
    // ordinary Cargo builds never require a staged sidecar (see docs/BUILD.md).
    // Codegen caches icon bytes, so explicitly track their generated inputs to
    // refresh the context after an artwork change.
    println!("cargo:rerun-if-changed=icons/AppIcon.icns");
    println!("cargo:rerun-if-changed=icons/AppIcon.png");
    tauri_build::build()
}
