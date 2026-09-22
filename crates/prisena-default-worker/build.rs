fn main() {
    println!("cargo:rerun-if-env-changed=PRISENA_PLUGIN_ID");
    println!("cargo:rustc-check-cfg=cfg(prisena_plugin_selected)");
    println!("cargo:rustc-check-cfg=cfg(prisena_plugin, values(any()))");
    if let Ok(plugin_id) = std::env::var("PRISENA_PLUGIN_ID") {
        assert!(
            !plugin_id.is_empty()
                && plugin_id.len() <= 64
                && plugin_id
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
            "invalid compiled plugin identity"
        );
        println!("cargo:rustc-cfg=prisena_plugin_selected");
        println!("cargo:rustc-cfg=prisena_plugin=\"{plugin_id}\"");
        println!("cargo:rustc-env=PRISENA_COMPILED_PLUGIN_ID={plugin_id}");
    }
}
