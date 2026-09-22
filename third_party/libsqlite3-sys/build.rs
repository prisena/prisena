//! Deliberately has no pkg-config, system SQLite or environment-selected source lane.
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

fn main() {
    for unsupported in ["LOADABLE_EXTENSION", "PREUPDATE_HOOK", "SESSION"] {
        assert!(env::var_os(format!("CARGO_FEATURE_{unsupported}")).is_none(),
            "unsupported SQLCipher build feature");
    }
    for (name, value) in env::vars_os() {
        let name = name.to_string_lossy();
        if name.ends_with("OPENSSL_NO_VENDOR") {
            assert!(value == "0", "SQLCipher requires the pinned vendored OpenSSL");
        }
    }
    let source = fs::read("sqlcipher/sqlite3.c").expect("vendored SQLCipher source");
    assert_eq!(format!("{:x}", Sha256::digest(&source)),
        "8640c653acadf665cce6331646f60b5b74a4690746f2c4a2d8f688a0570a0c0c",
        "SQLCipher source checksum differs from the reviewed 4.19.0 amalgamation");
    let include = env::var_os("DEP_OPENSSL_INCLUDE").expect("vendored OpenSSL include");
    let mut build = cc::Build::new();
    build.file("sqlcipher/sqlite3.c").include("sqlcipher").include(include)
        .warnings(false).flag_if_supported("-fno-strict-aliasing");
    for (name, value) in [
        ("SQLITE_CORE", None), ("SQLITE_THREADSAFE", Some("1")),
        ("SQLITE_HAS_CODEC", None), ("SQLCIPHER_CRYPTO_OPENSSL", None),
        ("SQLITE_TEMP_STORE", Some("3")),
        ("SQLITE_EXTRA_INIT", Some("sqlcipher_extra_init")),
        ("SQLITE_EXTRA_SHUTDOWN", Some("sqlcipher_extra_shutdown")),
        ("SQLITE_ENABLE_API_ARMOR", None), ("SQLITE_ENABLE_COLUMN_METADATA", None),
        ("SQLITE_DEFAULT_FOREIGN_KEYS", Some("1")),
        ("SQLITE_OMIT_LOAD_EXTENSION", None), ("HAVE_STDINT_H", Some("1")),
    ] { build.define(name, value); }
    if env::var_os("CARGO_FEATURE_UNLOCK_NOTIFY").is_some() {
        build.define("SQLITE_ENABLE_UNLOCK_NOTIFY", None);
    }
    build.compile("sqlcipher");
    fs::copy("sqlcipher/bindgen_bundled_version.rs",
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bindgen.rs"))
        .expect("copy reviewed SQLite ABI bindings");
    println!("cargo:rerun-if-changed=sqlcipher/sqlite3.c");
    println!("cargo:rerun-if-changed=sqlcipher/sqlite3.h");
    println!("cargo:rerun-if-changed=sqlcipher/bindgen_bundled_version.rs");
    println!("cargo:include={}", PathBuf::from("sqlcipher").canonicalize().unwrap().display());
}
