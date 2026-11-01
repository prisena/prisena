//! Compile-time binding to this selected source/build cohort.
pub(super) const TOKIO_VERSION: [u16; 3] = [1, 53, 1];
pub(super) const RUST_VERSION: [u16; 3] = [1, 98, 1];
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
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")),
        "name = \"tokio\"\nversion = \"1.53.1\"\n"
    ));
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
