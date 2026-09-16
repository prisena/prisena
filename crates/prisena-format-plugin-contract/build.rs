use std::{env, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=PROTOC");
    let descriptor_path = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?)
        .join("prisena_format_worker_descriptor.bin");
    let protoc = env::var_os("PROTOC").unwrap_or_else(|| "protoc".into());
    let version = Command::new(&protoc).arg("--version").output()?;
    if !version.status.success() || String::from_utf8(version.stdout)?.trim() != "libprotoc 33.4" {
        return Err("Prisena requires protoc 33.4 for the exact Worker descriptor set".into());
    }
    println!("cargo:rerun-if-changed=proto/format_worker.proto");
    tonic_prost_build::configure()
        .boxed(".prisena.format_worker.v2.SourceAuthority.scope.remote")
        .file_descriptor_set_path(descriptor_path)
        .compile_protos(&["proto/format_worker.proto"], &["proto"])?;
    Ok(())
}
