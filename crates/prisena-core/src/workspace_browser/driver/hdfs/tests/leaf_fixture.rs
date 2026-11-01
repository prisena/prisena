//! Optional component fixture; migration to the leaf's test-support is separate.
//! Uses ONLY Cargo's public compiler-artifact JSON and metadata resolve graph.
//! Collect reports before cargo test; never run nested Cargo while the test
//! runner may hold its build lock. No Cargo fingerprint/file-name parsing.
//!
//! From the repository root:
//! cargo build -p prisena-hdfs-nn --lib --locked --message-format=json > target/wph1-leaf-artifacts.jsonl
//! cargo metadata --locked --format-version=1 > target/wph1-leaf-metadata.json
//! PRISENA_HDFS_LEAF_ARTIFACTS="$PWD/target/wph1-leaf-artifacts.jsonl" PRISENA_HDFS_LEAF_METADATA="$PWD/target/wph1-leaf-metadata.json" cargo test -p prisena-core --locked workspace_browser::driver::hdfs::tests::leaf_fixture::leaf_listing_uses_real_synthetic_batches_and_paid_cursors -- --ignored
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
}
#[derive(serde::Deserialize)]
struct Artifact {
    package_id: String,
    target: Target,
    filenames: Vec<PathBuf>,
}
#[derive(serde::Deserialize)]
struct Metadata {
    resolve: Resolve,
}
#[derive(serde::Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}
#[derive(serde::Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}
#[derive(serde::Deserialize)]
struct Dependency {
    name: String,
    pkg: String,
}

fn report(variable: &str) -> Vec<u8> {
    let path = std::env::var_os(variable)
        .unwrap_or_else(|| panic!("set {variable} using the documented Cargo JSON commands"));
    std::fs::read(path).unwrap()
}

fn library<'a>(artifacts: &'a [Artifact], package: Option<&str>, name: &str) -> &'a Artifact {
    let selected: Vec<_> = artifacts
        .iter()
        .filter(|artifact| {
            artifact.target.name == name
                && artifact.target.kind.iter().any(|kind| kind == "lib")
                && package.is_none_or(|id| artifact.package_id == id)
        })
        .collect();
    assert_eq!(
        selected.len(),
        1,
        "the public Cargo report must identify one {name} library; ambiguous cohorts are refused"
    );
    selected[0]
}

fn rlib(artifact: &Artifact) -> &Path {
    let files: Vec<_> = artifact
        .filenames
        .iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "rlib")
        })
        .collect();
    assert_eq!(files.len(), 1, "Cargo must report one compiled rlib");
    assert!(
        files[0].is_file(),
        "rebuild the artifact report after cleaning target"
    );
    files[0]
}

#[test]
#[ignore = "manual public-Cargo-JSON component fixture; migrate to leaf test-support separately"]
fn leaf_listing_uses_real_synthetic_batches_and_paid_cursors() {
    let mut artifacts = Vec::new();
    for message in String::from_utf8(report("PRISENA_HDFS_LEAF_ARTIFACTS"))
        .unwrap()
        .lines()
    {
        let value: serde_json::Value = serde_json::from_str(message).unwrap();
        if value["reason"] == "compiler-artifact" {
            artifacts.push(serde_json::from_value::<Artifact>(value).unwrap());
        }
    }
    let metadata: Metadata = serde_json::from_slice(&report("PRISENA_HDFS_LEAF_METADATA")).unwrap();
    let nn = library(&artifacts, None, "prisena_hdfs_nn");
    let node = metadata
        .resolve
        .nodes
        .iter()
        .find(|node| node.id == nn.package_id)
        .unwrap();
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let leaf = core.join("../prisena-hdfs-nn/src").canonicalize().unwrap();
    let adapter = core.join("src/workspace_browser/driver/hdfs/leaf_pages.rs");
    let fixture = core.join("src/workspace_browser/driver/hdfs/tests/leaf_fixture_cases.rs");
    let output_directory = rlib(nn).parent().unwrap();
    assert!(
        output_directory
            .canonicalize()
            .unwrap()
            .starts_with(core.join("../..").canonicalize().unwrap()),
        "fixture output must stay in this checkout"
    );
    let scratch = tempfile::Builder::new()
        .prefix("hdfs-leaf-fixture-")
        .tempdir_in(output_directory)
        .unwrap();
    for source in [
        "listing.rs",
        "proto.rs",
        "mechanism.rs",
        "mechanism_tests.rs",
        "transport.rs",
        "transport_tests.rs",
    ] {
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
        .arg(&binary);
    let directories: BTreeSet<_> = artifacts
        .iter()
        .flat_map(|artifact| &artifact.filenames)
        .filter_map(|file| file.parent())
        .collect();
    for directory in directories {
        rustc
            .arg("-L")
            .arg(format!("dependency={}", directory.display()));
    }
    for dependency in &node.deps {
        let artifact = library(&artifacts, Some(&dependency.pkg), &dependency.name);
        rustc
            .arg("--extern")
            .arg(format!("{}={}", dependency.name, rlib(artifact).display()));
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
