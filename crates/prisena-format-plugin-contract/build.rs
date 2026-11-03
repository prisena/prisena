use sha2::{Digest, Sha256};
use std::{env, path::PathBuf, process::Command};

#[path = "build_support/source_identity.rs"]
mod source_identity;

// The descriptor is part of the Host/Worker operation contract. This is the
// descriptor produced by the reference protoc 33.4 for format_worker.proto.
const EXPECTED_DESCRIPTOR_SHA256: &str =
    "83139c3bd9e385a1aaf22145ceef14ad020f7f1f981de1fadc4a4f745108549f";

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
            ".prisena.format_worker.v2.ReaderRangeSourceAuthority",
            ".prisena.format_worker.v2.ReaderReadiness",
            ".prisena.format_worker.v2.SourceReleased",
            ".prisena.format_worker.v2.SupplyReaderPartitionRequest",
            ".prisena.format_worker.v2.SupplyReaderCompletionRequest",
            ".prisena.format_worker.v2.ReaderAliasesReleasedEvent",
        ])
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.remote")
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.captured_copy")
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.reader_range")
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
/// `src/`, `proto/` and `build_support/`, plus the selected Reader reservation/
/// source closure (ADR-0249/HD-13), in sorted path order. Host and Worker both link this
/// crate, so binaries compiled from the same contract source carry the same
/// identity, while a stale Worker binary left in the target directory does not
/// (ADR-0155). The value depends only on file contents, never on time, paths
/// outside the enumerated closure or the executing toolchain. This is no binary
/// or complete dependency attestation; actual target/cohort gates still apply.
fn emit_build_identity() -> Result<(), Box<dyn std::error::Error>> {
    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("CARGO_MANIFEST_DIR is missing")?);
    for directory in source_identity::WATCHED_DIRECTORIES {
        // A directory entry also reruns this script when a file is added.
        println!("cargo:rerun-if-changed={directory}");
    }
    let identity = source_identity::collect_build_identity(&root)?;
    for relative in &identity.relative_files {
        println!("cargo:rerun-if-changed={}", relative.display());
    }
    println!(
        "cargo:rustc-env=PRISENA_BUILD_ID={}",
        &identity.sha256[..16]
    );
    Ok(())
}
