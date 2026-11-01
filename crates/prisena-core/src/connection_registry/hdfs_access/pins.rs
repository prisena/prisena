//! Compile-time binding to this selected source/build cohort.
#[cfg(test)]
pub(super) const TOKIO_VERSION: [u16; 3] = [1, 53, 1];
#[cfg(any(tokio_unstable, tokio_taskdump))]
compile_error!("HDFS task qualification requires stable Tokio without taskdump/tracing wrappers");
const fn has_pin(source: &str, pin: &str) -> bool {
    let source = source.as_bytes();
    let pin = pin.as_bytes();
    let mut offset = 0;
    while offset + pin.len() <= source.len() {
        let mut index = 0;
        while index < pin.len() && source[offset + index] == pin[index] {
            index += 1;
        }
        if index == pin.len() {
            return true;
        }
        offset += 1;
    }
    false
}
const _: () = {
    assert!(has_pin(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../rust-toolchain.toml"
        )),
        "channel = \"1.98.1\""
    ));
};
pub(super) const CONNECTIONS: usize = 256;
pub(super) const ID_BYTES: usize = 128;
// Existing settings bounds only. Detect drift at compile time without retaining
// the entire settings source in the runtime data or accepting caller numbers.
const _: () = {
    assert!(has_pin(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/application_settings.rs"
        )),
        "const MAX_CONNECTIONS: usize = 256;"
    ));
    assert!(has_pin(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/application_settings.rs"
        )),
        "const MAX_REGISTRY_ID_BYTES: usize = 128;"
    ));
    assert!(has_pin(
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml")),
        "tokio = { version = \"=1.53.1\""
    ));
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hdfs_locked_tokio_version_matches_the_workspace_pin() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        // Runtime IO deliberately avoids embedding the lock or adding a rustc
        // dep-info edge: unrelated lock growth must not consume const fuel.
        let lock = std::fs::read_to_string(path).expect("workspace lock is readable");
        let versions: Vec<_> = lock
            .split("[[package]]")
            .filter_map(|package| {
                let mut name = None;
                let mut version = None;
                for line in package.lines() {
                    if let Some(value) = line.strip_prefix("name = ") {
                        name = Some(value.trim_matches('"'));
                    }
                    if let Some(value) = line.strip_prefix("version = ") {
                        version = Some(value.trim_matches('"'));
                    }
                }
                (name == Some("tokio")).then_some(version).flatten()
            })
            .collect();
        assert_eq!(
            versions,
            [TOKIO_VERSION
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(".")]
        );
    }
}
