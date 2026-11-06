//! Private source mirrors only. No Cargo, protoc, native process, credential,
//! source qualification or original-payment authority is constructed here.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

const CORE_PROFILE: &str = "../prisena-core/src/hdfs_reader_startup/qualification.rs";
static NEXT_MIRROR: AtomicU64 = AtomicU64::new(0);

struct Mirror {
    directory: PathBuf,
    contract: PathBuf,
}
impl Mirror {
    fn populated() -> Self {
        let temp = std::env::temp_dir();
        let mut directory = None;
        for _ in 0..128 {
            let candidate = temp.join(format!(
                "prisena-source-identity-{}-{}",
                std::process::id(),
                NEXT_MIRROR.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    directory = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("cannot create exclusive source mirror: {error}"),
            }
        }
        let directory = directory.expect("exclusive source mirror name exhausted");
        let mirror = Self {
            contract: directory.join("crates/prisena-format-plugin-contract"),
            directory,
        };
        fs::create_dir_all(&mirror.contract).unwrap();
        for directory in WATCHED_DIRECTORIES {
            fs::create_dir_all(mirror.contract.join(directory)).unwrap();
        }
        for file in REQUIRED_FILES.iter().chain(REQUIRED_DIRECTORY_FILES) {
            let path = mirror.contract.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("// selected mirror source: {file}\n")).unwrap();
        }
        mirror
    }
}
impl Drop for Mirror {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.directory)
            && !std::thread::panicking()
        {
            panic!("cannot remove own source mirror: {error}");
        }
    }
}

#[test]
fn missing_required_core_profile_refuses_identity() {
    let mirror = Mirror::populated();
    collect_build_identity(&mirror.contract).unwrap();
    fs::remove_file(mirror.contract.join(CORE_PROFILE)).unwrap();
    let error = collect_build_identity(&mirror.contract).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(error.to_string().contains(CORE_PROFILE));
}

#[test]
fn missing_required_root_lock_refuses_identity() {
    const ROOT_LOCK: &str = "../../Cargo.lock";
    let mirror = Mirror::populated();
    collect_build_identity(&mirror.contract).unwrap();
    fs::remove_file(mirror.contract.join(ROOT_LOCK)).unwrap();
    let error = collect_build_identity(&mirror.contract).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn actual_open_payer_and_channel_identity_are_required_content_inputs() {
    for relative in [
        "../../src-tauri/src/host.rs",
        "../prisena-core/src/host.rs",
        "../prisena-core/src/host/hdfs_open_funding.rs",
        "../prisena-format-plugin-host/src/operation.rs",
        "../prisena-format-plugin-host/src/operation/job_channel.rs",
    ] {
        let mirror = Mirror::populated();
        let before = collect_build_identity(&mirror.contract).unwrap();
        let path = mirror.contract.join(relative);
        fs::write(
            &path,
            "// changed actual original owner or delivery identity\n",
        )
        .unwrap();
        let after = collect_build_identity(&mirror.contract).unwrap();
        assert_eq!(before.relative_files, after.relative_files);
        assert_ne!(before.sha256, after.sha256, "{relative}");
        fs::remove_file(path).unwrap();
        assert_eq!(
            collect_build_identity(&mirror.contract).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}

#[test]
fn same_root_lock_manifest_or_toolchain_path_with_changed_contents_changes_identity() {
    for relative in [
        "../../Cargo.lock",
        "../../Cargo.toml",
        "../../rust-toolchain.toml",
    ] {
        let mirror = Mirror::populated();
        let path = mirror.contract.join(relative);
        fs::write(&path, "# original selected dependency/toolchain source\n").unwrap();
        let before = collect_build_identity(&mirror.contract).unwrap();
        fs::write(path, "# changed selected dependency/toolchain source\n").unwrap();
        let after = collect_build_identity(&mirror.contract).unwrap();
        assert_eq!(before.relative_files, after.relative_files, "{relative}");
        assert_ne!(before.sha256, after.sha256, "{relative}");
    }
}

#[test]
fn same_path_and_type_name_with_changed_implementation_changes_identity() {
    let mirror = Mirror::populated();
    let profile = mirror.contract.join(CORE_PROFILE);
    fs::write(
        &profile,
        "pub struct NativeStartupQualification;\nimpl NativeStartupQualification { fn ready() -> bool { false } }\n",
    )
    .unwrap();
    let before = collect_build_identity(&mirror.contract).unwrap();
    fs::write(
        profile,
        "pub struct NativeStartupQualification;\nimpl NativeStartupQualification { fn ready() -> bool { true } }\n",
    )
    .unwrap();
    let after = collect_build_identity(&mirror.contract).unwrap();
    assert_eq!(before.relative_files, after.relative_files);
    assert_ne!(before.sha256, after.sha256);
}

#[test]
fn new_core_authority_source_is_watched_collected_and_changes_identity() {
    const DIRECTORY: &str = "../prisena-core/src/hdfs_reader_startup";
    const NEW_SOURCE: &str = "../prisena-core/src/hdfs_reader_startup/authority/native.rs";
    let mirror = Mirror::populated();
    let before = collect_build_identity(&mirror.contract).unwrap();
    let path = mirror.contract.join(NEW_SOURCE);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "pub struct NativeReaderAuthority;\n").unwrap();
    let after = collect_build_identity(&mirror.contract).unwrap();
    assert!(WATCHED_DIRECTORIES.contains(&DIRECTORY));
    assert!(!before.relative_files.contains(&PathBuf::from(NEW_SOURCE)));
    assert!(after.relative_files.contains(&PathBuf::from(NEW_SOURCE)));
    assert_ne!(before.sha256, after.sha256);
}

#[test]
fn selected_hdfs_capture_document_and_sdk_changes_and_new_callers_change_identity() {
    for directory in [
        "../prisena-plugin-sdk/src",
        "../prisena-parquet/src",
        "../prisena-parquet-admission/src",
        "../../plugins/formats/parquet/native/src",
    ] {
        let mirror = Mirror::populated();
        let before = collect_build_identity(&mirror.contract).unwrap();
        let path = mirror
            .contract
            .join(directory)
            .join("actual_hdfs_caller.rs");
        fs::write(&path, "// original selected caller A\n").unwrap();
        let added = collect_build_identity(&mirror.contract).unwrap();
        assert_ne!(before.sha256, added.sha256);
        fs::write(&path, "// original selected caller B\n").unwrap();
        let changed = collect_build_identity(&mirror.contract).unwrap();
        assert_ne!(added.sha256, changed.sha256);
        assert_eq!(added.relative_files, changed.relative_files);
    }
}

#[test]
fn actual_native_owner_and_factory_sources_are_required_identity_inputs() {
    for relative in [
        "../prisena-core/src/hdfs_account/host_native_base.rs",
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
    ] {
        let mirror = Mirror::populated();
        let path = mirror.contract.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "// selected actual native owner A\n").unwrap();
        let before = collect_build_identity(&mirror.contract).unwrap();
        assert!(
            before.relative_files.contains(&PathBuf::from(relative)),
            "missing selected owner {relative}"
        );
        fs::write(&path, "// selected actual native owner B\n").unwrap();
        let after = collect_build_identity(&mirror.contract).unwrap();
        assert_eq!(before.relative_files, after.relative_files, "{relative}");
        assert_ne!(before.sha256, after.sha256, "{relative}");
        fs::remove_file(path).unwrap();
        assert_eq!(
            collect_build_identity(&mirror.contract).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "{relative}"
        );
    }
}

#[test]
fn new_native_owner_modules_are_watched_and_hashed_once() {
    for directory in [
        "../../third_party/bytes/src",
        "../../third_party/h2/src",
        "../../third_party/hyper/src",
        "../../third_party/tonic/src",
        "../prisena-core/src/host",
        "../../src-tauri/src",
        "../prisena-core/src/hdfs_account",
        "../prisena-format-worker-runtime/src",
        "../prisena-format-plugin-host/src",
        "../prisena-default-worker/src",
        "../prisena-core/src/host/hdfs_open_funding",
        "../prisena-core/src/connection_registry/hdfs_access",
        "../prisena-core/src/workspace_browser/application/hdfs_source",
    ] {
        let mirror = Mirror::populated();
        let before = collect_build_identity(&mirror.contract).unwrap();
        assert!(
            before
                .relative_files
                .windows(2)
                .all(|pair| pair[0] != pair[1])
        );
        let relative = Path::new(directory).join("future_selected_owner.rs");
        let path = mirror.contract.join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "// selected caller added after current census\n").unwrap();
        let added = collect_build_identity(&mirror.contract).unwrap();
        assert_eq!(
            added
                .relative_files
                .iter()
                .filter(|entry| **entry == relative)
                .count(),
            1,
            "{directory}"
        );
        assert_ne!(before.sha256, added.sha256, "{directory}");
        assert!(
            added
                .relative_files
                .windows(2)
                .all(|pair| pair[0] != pair[1])
        );
    }
}
