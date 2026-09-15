fn main() {
    let selected_worker = std::env::var_os("CARGO_FEATURE_SELECTED_WORKER").is_some();
    if selected_worker {
        // The selected host ships only the active selected tree. Its direct
        // Cargo compile must not require Compatibility Cohort icons or global
        // Generator helpers. Tauri's merge uses null as deletion.
        const CONFIG: &str = r#"{"bundle":{"resources":null,"icon":null}}"#;
        // Safety: a Cargo build script is single-threaded, and this happens
        // before tauri-build or another library reads the process environment.
        unsafe { std::env::set_var("TAURI_CONFIG", CONFIG) };
        println!("cargo:rustc-env=TAURI_CONFIG={CONFIG}");
    }
    // Tauri's context macro requires a PNG even when icon generation has not
    // run (for example, a Rust-only test from a clean checkout). Materialize a
    // tiny fallback only when the real generated icon is absent; never replace
    // `bundle.icon` contains only the compiled ICNS, but Tauri's generated
    // context still expects this path during Rust-only checks. It is not bundled.
    const ICON: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 80, 208, 177, 250,
        15, 0, 2, 124, 1, 134, 110, 214, 86, 86, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let icon_dir = std::path::Path::new("icons");
    let icon_path = icon_dir.join("icon.png");
    if !icon_path.exists() {
        std::fs::create_dir_all(icon_dir).expect("create prototype icon directory");
        std::fs::write(icon_path, ICON).expect("write prototype icon");
    }
    // Rust-only checks do not need the Java writers. Tauri requires every
    // resource directory to exist even when it contains no files. Native CLI
    // builds prepare the runtime, and beforeBundleCommand verifies it in full.
    if !selected_worker {
        std::fs::create_dir_all("resources/generator-runtime")
            .expect("create generator resource directory");
        std::fs::create_dir_all("resources/orc-generator")
            .expect("create ORC generator resource directory");
    }
    tauri_build::build()
}
