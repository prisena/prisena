use sha2::{Digest, Sha256};
use std::{env, path::PathBuf, process::Command};

// The descriptor is part of the Host/Worker contract identity. This is the
// descriptor produced by the reference protoc 33.4 for format_worker.proto.
const EXPECTED_DESCRIPTOR_SHA256: &str =
    "6fd6e651737067718a71355a383756cfa1e83936c803abeb74e288c9f6b14092";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=PROTOC");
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
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.remote")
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
