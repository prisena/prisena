fn main() {
    println!(
        "cargo:rustc-env=PRISENA_CAPTURE_PROFILE={}",
        std::env::var("PROFILE").unwrap_or_default()
    );
    println!("cargo:rerun-if-env-changed=PRISENA_BUILD_CONFIG");
    let root = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"),
    )
    .join("..");
    let config = root.join(
        std::env::var_os("PRISENA_BUILD_CONFIG")
            .unwrap_or_else(|| "build-configs/default.json".into()),
    );
    println!("cargo:rerun-if-changed={}", config.display());
    let selection: serde_json::Value = serde_json::from_slice(
        &std::fs::read(config).expect("read the application build configuration"),
    )
    .expect("decode the application build configuration");
    let developer_detail = selection
        .get("developerDetail")
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    let remote_sources = selection
        .get("remoteSources")
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    println!("cargo:rustc-check-cfg=cfg(prisena_remote_sources)");
    if remote_sources {
        #[cfg(not(feature = "remote-sources"))]
        panic!(
            "Build this selection with bun run dev or bun run app:build so the Host enables remote-sources"
        );
        #[cfg(feature = "remote-sources")]
        println!("cargo:rustc-cfg=prisena_remote_sources");
    }
    let loopback = remote_sources
        && selection["plugins"]
            .as_array()
            .is_some_and(|plugins| plugins.iter().any(|id| id == "parquet"));
    println!("cargo:rustc-check-cfg=cfg(prisena_loopback)");
    if loopback {
        #[cfg(not(feature = "development-loopback"))]
        panic!(
            "Build this selection with bun run dev or bun run app:build so the Host enables development-loopback"
        );
        #[cfg(feature = "development-loopback")]
        println!("cargo:rustc-cfg=prisena_loopback");
    }
    println!(
        "cargo:rustc-env=PRISENA_DEVELOPER_DETAIL={}",
        u8::from(developer_detail)
    );
    let delta_memory_ceiling = selection
        .get("deltaMemoryCeiling")
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    assert!(
        !delta_memory_ceiling
            || !remote_sources
                && selection["plugins"]
                    .as_array()
                    .is_some_and(|plugins| plugins.iter().any(|plugin| plugin == "delta")),
        "deltaMemoryCeiling requires a local selection with the Delta plugin"
    );
    println!(
        "cargo:rustc-env=PRISENA_DELTA_MEMORY_CEILING={}",
        u8::from(delta_memory_ceiling)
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
