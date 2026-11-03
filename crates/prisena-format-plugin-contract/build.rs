use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

// The descriptor is part of the Host/Worker operation contract. This is the
// descriptor produced by the reference protoc 33.4 for format_worker.proto.
const EXPECTED_DESCRIPTOR_SHA256: &str =
    "3c2a5c7b83d2ee4e1e45935585538c0d93a6d4b66c9bc6022bd854419e2689a9";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=PROTOC");
    emit_build_identity()?;
    let descriptor_path = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?)
        .join("prisena_format_worker_descriptor.bin");
    let protoc = env::var_os("PROTOC").unwrap_or_else(|| "protoc".into());
    let version = Command::new(&protoc).arg("--version").output()?;
    if !version.status.success()
        || !String::from_utf8(version.stdout)?
            .trim()
            .starts_with("libprotoc ")
    {
        return Err("Prisena requires a working protoc executable".into());
    }
    println!("cargo:rerun-if-changed=proto/format_worker.proto");
    tonic_prost_build::configure()
        .skip_debug([
            ".prisena.format_worker.v2.LocalSourceAuthority",
            ".prisena.format_worker.v2.CapturedCopySourceAuthority",
            ".prisena.format_worker.v2.SupplyReaderRangeRequest",
        ])
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.remote")
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.captured_copy")
        .boxed(".prisena.format_worker.v2.JobRequest.body.submit")
        .boxed(".prisena.format_worker.v2.JobEvent.event.snapshot")
        .file_descriptor_set_path(&descriptor_path)
        .compile_protos(&["proto/format_worker.proto"], &["proto"])?;
    let descriptor = std::fs::read(&descriptor_path)?;
    let actual = format!("{:x}", Sha256::digest(&descriptor));
    if actual != EXPECTED_DESCRIPTOR_SHA256 {
        return Err(format!(
            "protoc generated a different Worker descriptor set (SHA-256 {actual}); expected {EXPECTED_DESCRIPTOR_SHA256} from protoc 33.4"
        ).into());
    }
    Ok(())
}

/// Emit `PRISENA_BUILD_ID`: the first 16 hex digits of a SHA-256 over this
/// crate's own `Cargo.toml`, `build.rs` and every regular non-hidden file below
/// `src/` and `proto/`, plus the selected Reader reservation/source closure
/// below (ADR-0249), in sorted path order. Host and Worker both link this
/// crate, so binaries compiled from the same contract source carry the same
/// identity, while a stale Worker binary left in the target directory does not
/// (ADR-0155). The value depends only on file contents, never on time, paths
/// outside the enumerated closure or the executing toolchain. This is no binary
/// or complete dependency attestation; actual target/cohort gates still apply.
fn emit_build_identity() -> Result<(), Box<dyn std::error::Error>> {
    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("CARGO_MANIFEST_DIR is missing")?);
    let mut inputs = vec![PathBuf::from("Cargo.toml"), PathBuf::from("build.rs")];
    for directory in ["src", "proto"] {
        // A directory entry also reruns this script when a file is added.
        println!("cargo:rerun-if-changed={directory}");
        collect_files(&root, Path::new(directory), &mut inputs)?;
    }
    // The private Reader grant's original-payment interpretation includes the
    // NN quote, complete observation/storage bound and measured Reader owners.
    // Bind their selected source to the same Host/Reader contract identity,
    // without introducing a Host dependency on the Reader runtime or DN leaf.
    for directory in [
        "../prisena-hdfs-contract/src",
        "../prisena-hdfs-nn/src",
        "../prisena-hdfs-file-observation/src",
        "../prisena-hdfs-mapped-storage/src",
        "../prisena-format-worker-runtime/src/hdfs_reader_serve",
        "../prisena-format-plugin-host/src/hdfs_reader_startup",
    ] {
        println!("cargo:rerun-if-changed={directory}");
        collect_files(&root, Path::new(directory), &mut inputs)?;
    }
    for file in [
        "../prisena-hdfs-contract/Cargo.toml",
        "../prisena-hdfs-nn/Cargo.toml",
        "../prisena-hdfs-auth/src/reader_supply.rs",
        "../prisena-hdfs-file-observation/Cargo.toml",
        "../prisena-hdfs-mapped-storage/Cargo.toml",
        "../prisena-format-worker-runtime/Cargo.toml",
        "../prisena-format-worker-runtime/src/hdfs_reader_serve.rs",
        "../prisena-format-worker-runtime/src/hdfs_reader_startup.rs",
        "../prisena-format-worker-runtime/src/lib.rs",
        "../prisena-format-plugin-host/src/hdfs_reader_startup.rs",
        "../prisena-default-worker/src/main.rs",
        "../prisena-default-worker/src/lib.rs",
    ] {
        inputs.push(PathBuf::from(file));
    }
    inputs.sort();
    let mut digest = Sha256::new();
    digest.update(b"prisena-build-identity-v1\0");
    for relative in &inputs {
        println!("cargo:rerun-if-changed={}", relative.display());
        let name = relative
            .to_str()
            .ok_or("contract source path is not UTF-8")?
            .replace('\\', "/");
        let bytes = fs::read(root.join(relative))?;
        digest.update((name.len() as u64).to_be_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(&bytes);
    }
    let identity = format!("{:x}", digest.finalize());
    println!("cargo:rustc-env=PRISENA_BUILD_ID={}", &identity[..16]);
    Ok(())
}

fn collect_files(root: &Path, relative: &Path, output: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = relative.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_files(root, &path, output)?;
        } else if file_type.is_file() {
            output.push(path);
        }
    }
    Ok(())
}
