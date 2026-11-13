//! Shared build-time source identity selection. Unit tests compile this same
//! implementation; no filesystem or identity constructor enters the production
//! contract library. These hashes identify source, not payment or qualification.

use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Build.rs watches these directories as well as the collected files, so adding
/// a real source/Authority file changes the next selected identity. This is a
/// source-file closure only, not a Host -> Core/WorkerRuntime/DN dependency.
pub(crate) const WATCHED_DIRECTORIES: &[&str] = &[
    "src",
    "proto",
    "build_support",
    "../prisena-hdfs-contract/src",
    "../prisena-hdfs-nn/src",
    "../prisena-hdfs-dn/src",
    "../prisena-hdfs-file-observation/src",
    "../prisena-hdfs-mapped-storage/src",
    "../prisena-format-worker-runtime/src",
    "../prisena-format-plugin-host/src",
    "../prisena-default-worker/src",
    "../prisena-plugin-sdk/src",
    "../prisena-parquet/src",
    "../prisena-parquet-admission/src",
    "../../plugins/formats/parquet/native/src",
    "../prisena-core/src/host",
    "../prisena-core/src/captured_copy",
    "../../src-tauri/src",
    "../../third_party/bytes/src",
    "../../third_party/h2/src",
    "../../third_party/hyper/src",
    "../../third_party/tonic/src",
    "../../third_party/http/src",
    "../../third_party/tokio/src",
    "../../third_party/tokio-util/src",
    "../../third_party/tower/src",
    "../../third_party/want/src",
    "../../third_party/tauri/src",
    "../../third_party/tauri-runtime/src",
    "../../third_party/tauri-runtime-wry/src",
    "../../third_party/wry/src",
    "../../third_party/tauri/scripts",
    "../prisena-core/src/connection_registry/hdfs_access",
    "../prisena-core/src/workspace_browser/application/hdfs_source",
    "../prisena-core/src/hdfs_account",
    "../prisena-core/src/hdfs_reader_export",
    "../prisena-core/src/hdfs_reader_startup",
];

// Required entry facades and graph inputs stay mandatory even when their
// implementation directory is also watched. Bind the actual Core wrapper,
// ControlArc, runner/runtime and original native payer/source-profile facades.
const REQUIRED_FILES: &[&str] = &[
    "Cargo.toml",
    "build.rs",
    // Bind the selected graph/pin declarations; actual runtime/platform cohort
    // qualification remains separate from this source-content identity.
    "../../Cargo.lock",
    "../../Cargo.toml",
    "../../rust-toolchain.toml",
    "../../src-tauri/Cargo.toml",
    "../../third_party/bytes/Cargo.toml",
    "../../third_party/bytes/Cargo.toml.orig",
    "../../third_party/bytes/source-inventory.json",
    "../../third_party/bytes/native-funding.patch",
    "../../third_party/bytes/upstream/inventory.json",
    "../../third_party/bytes/upstream/bytes-1.12.1.crate",
    "../../third_party/h2/Cargo.toml",
    "../../third_party/h2/Cargo.toml.orig",
    "../../third_party/h2/source-inventory.json",
    "../../third_party/h2/native-bootstrap.patch",
    "../../third_party/h2/upstream/inventory.json",
    "../../third_party/h2/upstream/h2-0.4.15.crate",
    "../../third_party/hyper/Cargo.toml",
    "../../third_party/hyper/Cargo.toml.orig",
    "../../third_party/hyper/source-inventory.json",
    "../../third_party/hyper/native-bootstrap.patch",
    "../../third_party/hyper/upstream/inventory.json",
    "../../third_party/hyper/upstream/hyper-1.11.0.crate",
    "../../third_party/tonic/Cargo.toml",
    "../../third_party/tonic/Cargo.toml.orig",
    "../../third_party/tonic/source-inventory.json",
    "../../third_party/tonic/native-bootstrap.patch",
    "../../third_party/tonic/upstream/inventory.json",
    "../../third_party/tonic/upstream/tonic-0.14.6.crate",
    "../../third_party/http/Cargo.toml",
    "../../third_party/http/Cargo.toml.orig",
    "../../third_party/http/source-inventory.json",
    "../../third_party/http/native-funding.patch",
    "../../third_party/http/upstream/inventory.json",
    "../../third_party/http/upstream/http-1.4.2.crate",
    "../../third_party/tokio/Cargo.toml",
    "../../third_party/tokio/Cargo.toml.orig",
    "../../third_party/tokio/source-inventory.json",
    "../../third_party/tokio/native-current.patch",
    "../../third_party/tokio/upstream/inventory.json",
    "../../third_party/tokio/upstream/tokio-1.53.1.crate",
    "../../third_party/tokio-util/Cargo.toml",
    "../../third_party/tokio-util/Cargo.toml.orig",
    "../../third_party/tokio-util/source-inventory.json",
    "../../third_party/tokio-util/native-cancellation.patch",
    "../../third_party/tokio-util/upstream/inventory.json",
    "../../third_party/tokio-util/upstream/tokio-util-0.7.19.crate",
    "../../third_party/tower/Cargo.toml",
    "../../third_party/tower/Cargo.toml.orig",
    "../../third_party/tower/source-inventory.json",
    "../../third_party/tower/native-ownership.patch",
    "../../third_party/tower/upstream/inventory.json",
    "../../third_party/tower/upstream/tower-0.5.3.crate",
    "../../third_party/want/Cargo.toml",
    "../../third_party/want/Cargo.toml.orig",
    "../../third_party/want/source-inventory.json",
    "../../third_party/want/native-ownership.patch",
    "../../third_party/want/upstream/inventory.json",
    "../../third_party/want/upstream/want-0.3.1.crate",
    "../../third_party/tauri/Cargo.toml",
    "../../third_party/tauri/Cargo.toml.orig",
    "../../third_party/tauri/source-inventory.json",
    "../../third_party/tauri/native-ownership.patch",
    "../../third_party/tauri/upstream/inventory.json",
    "../../third_party/tauri/upstream/tauri-2.11.5.crate",
    "../../third_party/tauri-runtime/Cargo.toml",
    "../../third_party/tauri-runtime/Cargo.toml.orig",
    "../../third_party/tauri-runtime/source-inventory.json",
    "../../third_party/tauri-runtime/native-ownership.patch",
    "../../third_party/tauri-runtime/upstream/inventory.json",
    "../../third_party/tauri-runtime/upstream/tauri-runtime-2.11.3.crate",
    "../../third_party/tauri-runtime-wry/Cargo.toml",
    "../../third_party/tauri-runtime-wry/Cargo.toml.orig",
    "../../third_party/tauri-runtime-wry/source-inventory.json",
    "../../third_party/tauri-runtime-wry/native-ownership.patch",
    "../../third_party/tauri-runtime-wry/upstream/inventory.json",
    "../../third_party/tauri-runtime-wry/upstream/tauri-runtime-wry-2.11.4.crate",
    "../../third_party/wry/Cargo.toml",
    "../../third_party/wry/Cargo.toml.orig",
    "../../third_party/wry/source-inventory.json",
    "../../third_party/wry/native-ownership.patch",
    "../../third_party/wry/upstream/inventory.json",
    "../../third_party/wry/upstream/wry-0.55.1.crate",
    "../../src-tauri/build.rs",
    "../../src-tauri/src/host.rs",
    "../prisena-hdfs-contract/Cargo.toml",
    "../prisena-plugin-sdk/Cargo.toml",
    "../prisena-parquet/Cargo.toml",
    "../prisena-parquet-admission/Cargo.toml",
    "../../plugins/formats/parquet/native/Cargo.toml",
    "../prisena-hdfs-nn/Cargo.toml",
    "../prisena-hdfs-dn/Cargo.toml",
    "../prisena-hdfs-auth/src/lib.rs",
    "../prisena-hdfs-auth/src/reader_supply.rs",
    "../prisena-hdfs-file-observation/Cargo.toml",
    "../prisena-hdfs-mapped-storage/Cargo.toml",
    "../prisena-format-worker-runtime/Cargo.toml",
    "../prisena-format-worker-runtime/src/hdfs_reader_serve.rs",
    "../prisena-format-worker-runtime/src/hdfs_reader_startup.rs",
    "../prisena-format-worker-runtime/src/lib.rs",
    "../prisena-format-worker-runtime/src/reader_description.rs",
    "../prisena-format-worker-runtime/src/hdfs_execution.rs",
    "../prisena-format-worker-runtime/src/hdfs_value_retirement.rs",
    "../prisena-format-worker-runtime/src/projection_memory.rs",
    "../prisena-format-worker-runtime/src/projection_memory/open_response.rs",
    "../prisena-format-worker-runtime/src/hdfs_control.rs",
    "../prisena-format-worker-runtime/src/reader_job.rs",
    "../prisena-format-worker-runtime/src/reader_retirement.rs",
    "../prisena-format-worker-runtime/src/source.rs",
    "../prisena-format-worker-runtime/src/source_metadata.rs",
    "../prisena-format-worker-runtime/src/source_range.rs",
    "../prisena-format-worker-runtime/src/job.rs",
    "../prisena-format-worker-runtime/src/job/reader.rs",
    "../prisena-format-worker-runtime/src/job/retirement_group.rs",
    "../prisena-format-worker-runtime/src/job/retirement_driver.rs",
    "../prisena-format-worker-runtime/src/job/rejected_retirement.rs",
    "../prisena-format-worker-runtime/src/grpc/job_channel.rs",
    "../prisena-format-worker-runtime/src/descriptor_lane.rs",
    "../prisena-format-worker-runtime/src/grpc.rs",
    "../prisena-format-plugin-host/Cargo.toml",
    "../prisena-format-plugin-host/src/lib.rs",
    "../prisena-format-plugin-host/src/hdfs_reader_startup.rs",
    "../prisena-format-plugin-host/src/operation.rs",
    "../prisena-format-plugin-host/src/supervision.rs",
    "../prisena-format-plugin-host/src/operation/job_channel.rs",
    "../prisena-format-plugin-host/src/operation/reader_description.rs",
    "../prisena-format-plugin-host/src/operation/reader_metadata.rs",
    "../prisena-format-plugin-host/src/operation/retirement.rs",
    "../prisena-format-plugin-host/src/descriptor_lane.rs",
    "../prisena-format-plugin-host/src/descriptor_lane/control_retired.rs",
    "../prisena-default-worker/Cargo.toml",
    "../prisena-default-worker/src/main.rs",
    "../prisena-default-worker/src/lib.rs",
    "../prisena-core/Cargo.toml",
    "../prisena-core/src/lib.rs",
    "../prisena-core/src/host.rs",
    "../prisena-core/src/host_api.rs",
    "../prisena-core/src/source_authority.rs",
    "../prisena-core/src/captured_copy/store.rs",
    "../prisena-core/src/host/hdfs_open_funding.rs",
    "../prisena-core/src/host/hdfs_open_funding/identity.rs",
    "../prisena-core/src/connection_registry.rs",
    "../prisena-core/src/connection_registry/hdfs_access.rs",
    "../prisena-core/src/connection_registry/hdfs_access/reader_runner.rs",
    "../prisena-core/src/connection_registry/hdfs_access/supervisor/runtime.rs",
    "../prisena-core/src/hdfs_account.rs",
    "../prisena-core/src/hdfs_account/permit_split.rs",
    "../prisena-core/src/hdfs_account/reading.rs",
    "../prisena-core/src/hdfs_reader_export.rs",
    "../prisena-core/src/hdfs_reader_startup.rs",
];

// Required selected implementations inside watched directories must not silently
// disappear from the census. They are validated here, but hashed only once by
// directory collection; this list is not a second set of hash inputs.
const REQUIRED_DIRECTORY_FILES: &[&str] = &[
    "build_support/source_identity.rs",
    "../../third_party/tokio/src/runtime/park/native.rs",
    "../../third_party/tokio/src/native_current_funding.rs",
    "../../third_party/tokio-util/src/sync/cancellation_token.rs",
    "../../third_party/tower/src/buffer/worker.rs",
    "../../third_party/want/src/lib.rs",
    "../../third_party/tauri/scripts/ipc-protocol.js",
    "../../third_party/tauri/src/ipc/protocol.rs",
    "../../third_party/tauri/src/ipc/native_ingress.rs",
    "../../third_party/tauri-runtime/src/native_response.rs",
    "../../third_party/tauri-runtime-wry/src/native_response.rs",
    "../../third_party/wry/src/native_response.rs",
    "../../third_party/wry/src/native_reader_metadata_input.rs",
    "../../third_party/wry/src/native_reader_test_channel_source.rs",
    "../prisena-core/src/host/connection_control_base.rs",
    "../prisena-core/src/host/connection_control_worker.rs",
    "../prisena-core/src/host/native_preparation_bridge.rs",
    "../prisena-core/src/host/retained_current.rs",
    "../prisena-core/src/host/retained_current/source_scope.rs",
    "../prisena-format-plugin-host/src/operation/host_native_base.rs",
    "../prisena-format-worker-runtime/src/native_hdfs_base.rs",
    "../prisena-format-worker-runtime/src/native_hdfs_context.rs",
    "../prisena-format-worker-runtime/src/hdfs_owned_outcome.rs",
    "../prisena-format-worker-runtime/src/job/adapter_execution.rs",
    "../prisena-default-worker/src/adapter.rs",
    "../prisena-core/src/host/hdfs_open_funding/native_metadata.rs",
    "../prisena-core/src/host/hdfs_open_funding/browser_intent.rs",
    "../prisena-core/src/connection_registry/hdfs_access/file_activation.rs",
    "../prisena-core/src/workspace_browser/application/hdfs_source/activation/file_open.rs",
    "../prisena-format-plugin-host/src/hdfs_reader_startup/lanes.rs",
    "../prisena-format-plugin-host/src/hdfs_reader_startup/lanes/platform.rs",
    "../prisena-core/src/hdfs_account/reading/startup.rs",
    "../prisena-core/src/hdfs_account/reading/startup/native.rs",
    "../prisena-core/src/hdfs_account/reading/transport.rs",
    "../prisena-core/src/hdfs_reader_export/endpoints.rs",
    "../prisena-core/src/hdfs_reader_export/profile.rs",
    "../prisena-core/src/hdfs_reader_export/reservation.rs",
    "../prisena-core/src/hdfs_reader_export/retained_source.rs",
    "../prisena-core/src/hdfs_reader_export/source.rs",
    "../prisena-core/src/hdfs_reader_startup/qualification.rs",
];

#[derive(Debug)]
pub(crate) struct SourceIdentity {
    pub(crate) relative_files: Vec<PathBuf>,
    pub(crate) sha256: String,
}

pub(crate) fn collect_build_identity(root: &Path) -> io::Result<SourceIdentity> {
    let mut inputs: Vec<_> = REQUIRED_FILES.iter().map(PathBuf::from).collect();
    for directory in WATCHED_DIRECTORIES {
        collect_files(root, Path::new(directory), &mut inputs)?;
    }
    for required in REQUIRED_DIRECTORY_FILES {
        // A missing selected profile is an error even if its directory exists.
        // file_type also excludes a symlink the recursive walker would skip.
        let file_type = fs::symlink_metadata(root.join(required))
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("required build-identity source {required}: {error}"),
                )
            })?
            .file_type();
        if !file_type.is_file() || !inputs.iter().any(|path| path == Path::new(required)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "required build-identity source is not a selected regular file: {required}"
                ),
            ));
        }
    }
    inputs.sort();
    // Required facades may also live below recursively watched directories.
    // They remain mandatory, but each exact relative file is hashed once.
    inputs.dedup();
    // Preserve the existing domain tag, sorted relative path framing and exact
    // contents. No timestamps, absolute root, TypeId or type-name echo is used.
    let mut digest = Sha256::new();
    digest.update(b"prisena-build-identity-v1\0");
    for relative in &inputs {
        let name = relative
            .to_str()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "contract source path is not UTF-8",
                )
            })?
            .replace('\\', "/");
        let bytes = fs::read(root.join(relative))?;
        digest.update((name.len() as u64).to_be_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(&bytes);
    }
    Ok(SourceIdentity {
        relative_files: inputs,
        sha256: format!("{:x}", digest.finalize()),
    })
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

#[cfg(test)]
#[path = "source_identity/tests.rs"]
mod tests;
