//! The leaf's synthetic constructors are crate-private. Compile its ORIGINAL
//! five source files plus our production page adapter in a disposable test
//! crate, without changing the leaf, Cargo graph or any production visibility.
//! Exact dependency artifacts come from the running test's Cargo fingerprint;
//! never choose an arbitrary rlib from another feature build in target/.
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
struct Fingerprint {
    deps: Vec<(u64, String, bool, u64)>,
}

fn metadata(path: &Path) -> Fingerprint {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn library(profile: &Path, name: &str, expected: u64) -> (PathBuf, Fingerprint) {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(profile.join(".fingerprint")).unwrap() {
        let directory = entry.unwrap().path();
        let fingerprint = directory.join(format!("lib-{name}"));
        let Ok(text) = std::fs::read_to_string(&fingerprint) else {
            continue;
        };
        let raw: [u8; 8] = hex::decode(text.trim()).unwrap().try_into().unwrap();
        if u64::from_le_bytes(raw) != expected {
            continue;
        }
        let suffix = directory
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .rsplit_once('-')
            .unwrap()
            .1;
        let artifact = profile
            .join("deps")
            .join(format!("lib{name}-{suffix}.rlib"));
        if artifact.exists() {
            found.push((artifact, metadata(&fingerprint.with_extension("json"))));
        }
    }
    assert_eq!(
        found.len(),
        1,
        "one exact compiled {name} dependency is required"
    );
    found.pop().unwrap()
}

#[test]
fn leaf_listing_uses_real_synthetic_batches_and_paid_cursors() {
    let executable = std::env::current_exe().unwrap();
    let dependencies = executable.parent().unwrap();
    let profile = dependencies.parent().unwrap();
    let fingerprint = profile
        .join(".fingerprint")
        .join(executable.file_name().unwrap())
        .join("test-lib-prisena_core.json");
    // Cargo's fingerprint directory uses the package spelling, unlike the binary.
    let fingerprint = if fingerprint.exists() {
        fingerprint
    } else {
        let suffix = executable
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix("prisena_core-")
            .unwrap();
        profile
            .join(".fingerprint")
            .join(format!("prisena-core-{suffix}"))
            .join("test-lib-prisena_core.json")
    };
    let caller = metadata(&fingerprint);
    let nn = caller
        .deps
        .iter()
        .find(|dependency| dependency.1 == "prisena_hdfs_nn")
        .unwrap();
    let (_, nn_metadata) = library(profile, "prisena_hdfs_nn", nn.3);
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let leaf = core.join("../prisena-hdfs-nn/src").canonicalize().unwrap();
    let adapter = core.join("src/workspace_browser/driver/hdfs/leaf_pages.rs");
    let fixture = core.join("src/workspace_browser/driver/hdfs/tests/leaf_fixture_cases.rs");
    let scratch = tempfile::Builder::new()
        .prefix("hdfs-leaf-fixture-")
        .tempdir_in(profile)
        .unwrap();
    for source in ["listing.rs", "proto.rs", "mechanism.rs", "transport.rs"] {
        std::fs::copy(leaf.join(source), scratch.path().join(source)).unwrap();
    }
    let mut source = std::fs::read_to_string(leaf.join("lib.rs")).unwrap();
    source.push_str(&format!(
        "\nextern crate self as prisena_hdfs_nn;\n#[path = {adapter:?}] mod leaf_pages;\n#[path = {fixture:?}] mod adapter_fixture;\n"
    ));
    let root = scratch.path().join("lib.rs");
    std::fs::write(&root, source).unwrap();
    let binary = scratch.path().join("leaf-fixture");
    let mut rustc =
        std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    rustc
        .args([
            "--test",
            "--edition=2024",
            "--crate-name",
            "hdfs_leaf_fixture",
        ])
        .arg(&root)
        .arg("-o")
        .arg(&binary)
        .arg("-L")
        .arg(format!("dependency={}", dependencies.display()));
    for (_, name, _, hash) in nn_metadata.deps {
        let (artifact, _) = library(profile, &name, hash);
        rustc
            .arg("--extern")
            .arg(format!("{name}={}", artifact.display()));
    }
    let built = rustc.output().unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let tested = std::process::Command::new(binary)
        .arg("--nocapture")
        .output()
        .unwrap();
    assert!(
        tested.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&tested.stdout),
        String::from_utf8_lossy(&tested.stderr)
    );
    assert!(
        String::from_utf8_lossy(&tested.stdout)
            .contains("adapter_fixture::paid_pages_and_one_use_cursor")
    );
}
