use std::collections::BTreeSet;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use prisena_format_plugin_host::contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, PACKAGE_SCHEMA_V1, PlatformIdentity, PluginInventoryV1,
    RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1, SelectedPackageV1,
    Sha256Digest, SourceMode, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, FunctionRuntimeStatus, HostCatalog, StartupOutcome, start_inventory,
    start_inventory_with_operations,
};
use sha2::{Digest, Sha256};

const SIDECAR: &str = env!("CARGO_BIN_EXE_prisena-format-plugin-test-sidecar");
static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempTree {
    root: PathBuf,
}

impl TempTree {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-format-supervision-{}-{label}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn install(&self, workers: &[WorkerSpec]) -> (ExplicitInventoryProvider, HostCatalog) {
        let catalog = HostCatalog::managed().unwrap();
        self.install_for_catalog(workers, catalog)
    }

    fn install_for_catalog(
        &self,
        workers: &[WorkerSpec],
        catalog: HostCatalog,
    ) -> (ExplicitInventoryProvider, HostCatalog) {
        let platform = platform();
        let startup_contract = managed_startup_contract_identity_v1(&platform);
        let mut packages = Vec::new();
        for worker in workers {
            let package_directory = format!("packages/{}", worker.package_id);
            let executable_path = format!("{package_directory}/{}", worker.executable_name);
            fs::create_dir_all(self.root.join(&package_directory)).unwrap();
            fs::copy(SIDECAR, self.root.join(&executable_path)).unwrap();
            fs::set_permissions(
                self.root.join(&executable_path),
                fs::Permissions::from_mode(0o700),
            )
            .unwrap();
            let executable_bytes = fs::read(self.root.join(&executable_path)).unwrap();
            let artifact = ArtifactFileDeclarationV1 {
                artifact_id: "worker.main".into(),
                role: ArtifactFileRole::Worker,
                path: executable_path.clone(),
                bytes: executable_bytes.len().to_string(),
                unix_mode: "0700".into(),
                sha256: sha256(&executable_bytes),
            };
            let format = catalog.format(worker.format_id).unwrap();
            let recognition_function = catalog.function(worker.function_id).unwrap();
            let query_function_id = format!("{}.query", worker.format_id);
            let query_function = catalog.function(&query_function_id).unwrap();
            let generate_function_id = format!("{}.generate", worker.format_id);
            let generate_function = catalog.function(&generate_function_id).unwrap();
            let function_ids = vec![
                generate_function_id,
                query_function_id,
                worker.function_id.into(),
            ];
            let compiled_private_roles = recognition_function
                .uses
                .iter()
                .chain(&query_function.uses)
                .chain(&generate_function.uses)
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let manifest = FormatPackageManifestV1 {
                schema_version: PACKAGE_SCHEMA_V1.into(),
                package_id: worker.package_id.into(),
                startup_contract: startup_contract.clone(),
                platform: platform.clone(),
                provider: FormatProviderV1::WorkerGroup {
                    worker_group_id: worker.worker_group_id.into(),
                    build_groups: vec![
                        CoarseBuildGroup {
                            format_id: worker.format_id.into(),
                            kind: CoarseBuildGroupKind::Inspect,
                        },
                        CoarseBuildGroup {
                            format_id: worker.format_id.into(),
                            kind: CoarseBuildGroupKind::Query,
                        },
                        CoarseBuildGroup {
                            format_id: worker.format_id.into(),
                            kind: CoarseBuildGroupKind::Generate,
                        },
                    ],
                    compiled_private_roles,
                    executable_path,
                },
                artifact_files: vec![artifact.clone()],
                formats: vec![FormatContributionV1 {
                    format_id: worker.format_id.into(),
                    frontend_contract_sha256: format.frontend_contract_sha256.clone(),
                    provided_functions: function_ids.clone(),
                    source_modes: vec![SourceMode::LocalFd],
                    recognizers: vec![recognizer(worker.format_id)],
                }],
            };
            let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
            let manifest_path = format!("{package_directory}/manifest.json");
            fs::write(self.root.join(&manifest_path), &manifest_bytes).unwrap();
            packages.push(SelectedPackageV1 {
                entry_id: worker.worker_group_id.into(),
                display_name: worker.worker_group_id.into(),
                launch_policy: prisena_format_plugin_host::contract::WorkerLaunchPolicyV1::Eager,
                manifest_path,
                expected_artifact: ArtifactIdentity {
                    manifest_sha256: sha256(&manifest_bytes),
                    content_sha256: content_identity(&artifact),
                },
                selected_functions: function_ids,
                expected_worker: None,
            });
        }
        let inventory = PluginInventoryV1 {
            schema_version: INVENTORY_SCHEMA_V1.into(),
            startup_contract: startup_contract.clone(),
            function_catalog_sha256: catalog.sha256().clone(),
            packages,
        };
        fs::write(
            self.root.join("inventory.json"),
            serde_json::to_vec(&inventory).unwrap(),
        )
        .unwrap();
        (
            ExplicitInventoryProvider::new(
                self.root.clone(),
                "inventory.json".into(),
                startup_contract,
                catalog.sha256().clone(),
                platform,
            ),
            catalog,
        )
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct WorkerSpec {
    package_id: &'static str,
    worker_group_id: &'static str,
    executable_name: &'static str,
    format_id: &'static str,
    function_id: &'static str,
}

fn parquet_worker(executable_name: &'static str) -> WorkerSpec {
    WorkerSpec {
        package_id: "test.parquet.package",
        worker_group_id: "test.parquet.worker",
        executable_name,
        format_id: "parquet",
        function_id: "parquet.recognize",
    }
}

fn paimon_early_exit() -> WorkerSpec {
    WorkerSpec {
        package_id: "zz.paimon.package",
        worker_group_id: "zz.paimon.worker",
        executable_name: "worker-early-exit",
        format_id: "paimon",
        function_id: "paimon.recognize",
    }
}

fn paimon_slow_good() -> WorkerSpec {
    WorkerSpec {
        package_id: "zz.paimon.package",
        worker_group_id: "zz.paimon.worker",
        executable_name: "worker-paimon-slow-good",
        format_id: "paimon",
        function_id: "paimon.recognize",
    }
}

fn platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn recognizer(format_id: &str) -> RecognizerDeclarationV1 {
    if format_id == "parquet" {
        RecognizerDeclarationV1 {
            candidate_kind: RecognitionCandidateKind::File,
            all: vec![RecognitionRuleV1::Extension {
                extension: ".parquet".into(),
            }],
        }
    } else {
        RecognizerDeclarationV1 {
            candidate_kind: RecognitionCandidateKind::Directory,
            all: vec![RecognitionRuleV1::DirectoryMarker {
                path: "snapshot/LATEST".into(),
                marker_kind: prisena_format_plugin_host::contract::DirectoryMarkerKind::File,
            }],
        }
    }
}

fn startup(tree: &TempTree, workers: &[WorkerSpec]) -> StartupOutcome {
    let (provider, catalog) = tree.install(workers);
    start_inventory(&provider, &catalog)
}

fn assert_blocked_code(outcome: StartupOutcome, expected: &str) {
    let StartupOutcome::Blocked(blocked) = outcome else {
        panic!("worker failure published Ready");
    };
    let code = format!("{:?}", blocked.diagnostics[0].code);
    assert_eq!(code, expected);
}

#[test]
fn operation_ready_startup_requires_the_verified_catalog_artifact() {
    let tree = TempTree::new("missing-operation-catalog");
    let (provider, catalog) = tree.install(&[parquet_worker("worker-good")]);
    assert_blocked_code(
        start_inventory_with_operations(&provider, &catalog),
        "WorkerProtocolFailure",
    );
}

#[test]
fn real_sidecar_reaches_ready_then_correlated_shutdown_stops_and_reaps() {
    let tree = TempTree::new("ready");
    let sentinel = fs::File::open("/dev/null").unwrap();
    let sentinel_flags = unsafe { libc::fcntl(sentinel.as_raw_fd(), libc::F_GETFD) };
    assert!(sentinel.as_raw_fd() < 512);
    assert_ne!(sentinel.as_raw_fd(), 198);
    assert_eq!(
        unsafe {
            libc::fcntl(
                sentinel.as_raw_fd(),
                libc::F_SETFD,
                sentinel_flags & !libc::FD_CLOEXEC,
            )
        },
        0
    );
    let started = match startup(&tree, &[parquet_worker("worker-good")]) {
        StartupOutcome::Ready(started) => started,
        StartupOutcome::Blocked(blocked) => {
            panic!(
                "exact sidecar did not reach Ready: {:?}",
                blocked.diagnostics
            )
        }
    };
    assert!(matches!(
        started.presentation(),
        prisena_format_plugin_host::contract::StartupAdmissionState::Ready { .. }
    ));
    assert!(started.is_function_selected("parquet.recognize"));
    assert!(started.is_function_selected("parquet.query"));
    assert!(started.is_function_selected("parquet.generate"));
    assert!(!started.is_function_selected("parquet.open"));
    assert!(!started.is_function_selected("unknown.function"));
    let parquet = started.format("parquet").unwrap();
    assert_eq!(
        parquet.provided_function_ids,
        ["parquet.generate", "parquet.query", "parquet.recognize"]
    );
    assert_eq!(
        parquet.selected_function_ids,
        ["parquet.generate", "parquet.query", "parquet.recognize"]
    );
    fs::write(tree.root.join("candidate.parquet"), b"candidate").unwrap();
    let recognition_root =
        prisena_format_plugin_host::RecognitionRoot::open_authorized(&tree.root).unwrap();
    assert!(matches!(
        started.recognize_relative(&recognition_root, Path::new("candidate.parquet")),
        prisena_format_plugin_host::RecognitionOutcome::Recognized { ref format_id, .. }
            if format_id == "parquet"
    ));
    started.shutdown().unwrap();
    assert_eq!(
        unsafe {
            libc::fcntl(
                sentinel.as_raw_fd(),
                libc::F_SETFD,
                sentinel_flags | libc::FD_CLOEXEC,
            )
        },
        0
    );
}

#[test]
fn legacy_inventory_keeps_same_format_providers_and_rejects_bare_function_choice() {
    let tree = TempTree::new("same-format-providers");
    let second = WorkerSpec {
        package_id: "test.parquet.alternate.package",
        worker_group_id: "test.parquet.alternate",
        ..parquet_worker("worker-parquet-alternate-good")
    };
    let mut started = match startup(&tree, &[parquet_worker("worker-good"), second]) {
        StartupOutcome::Ready(started) => started,
        StartupOutcome::Blocked(blocked) => panic!(
            "distinct providers were rejected: {:?}",
            blocked.diagnostics
        ),
    };
    assert_eq!(started.formats().count(), 2);
    assert!(started.format("parquet").is_none());
    assert!(
        started
            .format_for_provider("test.parquet.worker", "parquet")
            .is_some()
    );
    assert!(
        started
            .format_for_provider("test.parquet.alternate", "parquet")
            .is_some()
    );
    assert_eq!(
        started.function_runtime_status("parquet.recognize"),
        FunctionRuntimeStatus::AmbiguousProvider
    );
    for provider in ["test.parquet.worker", "test.parquet.alternate"] {
        assert_eq!(
            started.function_runtime_status_for_provider(provider, "parquet.recognize"),
            FunctionRuntimeStatus::Available
        );
    }
    assert_ne!(
        started.worker_epoch("test.parquet.worker"),
        started.worker_epoch("test.parquet.alternate")
    );
    started.shutdown().unwrap();
}

#[test]
fn real_sidecar_rejects_bad_hello_oversized_frame_and_early_exit() {
    for (name, expected) in [
        ("worker-bad-hello", "WorkerIdentityMismatch"),
        ("worker-oversized-frame", "WorkerProtocolFailure"),
        ("worker-early-exit", "WorkerProtocolFailure"),
        ("worker-hello-exit", "WorkerProtocolFailure"),
        ("worker-extra-after-hello", "WorkerProtocolFailure"),
    ] {
        let tree = TempTree::new(name);
        assert_blocked_code(startup(&tree, &[parquet_worker(name)]), expected);
    }
    let tree = TempTree::new("compiled-cohort-mismatch");
    let mut forged = parquet_worker("worker-good");
    forged.worker_group_id = "forged.parquet.worker";
    assert_blocked_code(startup(&tree, &[forged]), "WorkerProtocolFailure");
}

#[test]
fn real_sidecar_silent_hello_hits_one_absolute_timeout_and_reaps() {
    let tree = TempTree::new("timeout");
    assert_blocked_code(
        startup(&tree, &[parquet_worker("worker-hello-timeout")]),
        "WorkerHelloTimeout",
    );
}

#[test]
fn worker_exit_after_ready_becomes_a_distinct_epoch_failure() {
    let tree = TempTree::new("epoch-failure");
    let StartupOutcome::Ready(mut started) =
        startup(&tree, &[parquet_worker("worker-exit-after-ready")])
    else {
        panic!("worker did not reach Ready before its delayed exit");
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(
        started.function_runtime_status("parquet.recognize"),
        FunctionRuntimeStatus::WorkerEpochFailed
    );
    assert!(started.shutdown().is_err());
}

#[test]
fn real_sidecar_that_never_reads_request_hits_the_same_deadline() {
    let tree = TempTree::new("no-read");
    assert_blocked_code(
        startup(&tree, &[parquet_worker("worker-no-read")]),
        "WorkerHelloTimeout",
    );
}

#[test]
fn partial_hello_cannot_extend_the_absolute_deadline() {
    let tree = TempTree::new("partial-hello");
    assert_blocked_code(
        startup(&tree, &[parquet_worker("worker-partial-hello")]),
        "WorkerHelloTimeout",
    );
}

#[test]
fn second_group_failure_gracefully_stops_the_first_before_blocking() {
    let tree = TempTree::new("cohort-failure");
    assert_blocked_code(
        startup(&tree, &[parquet_worker("worker-good"), paimon_early_exit()]),
        "WorkerProtocolFailure",
    );
}

#[test]
fn final_cohort_audit_rejects_first_worker_exiting_while_second_starts() {
    let tree = TempTree::new("cohort-final-audit");
    assert_blocked_code(
        startup(
            &tree,
            &[
                parquet_worker("worker-hello-exit-delayed"),
                paimon_slow_good(),
            ],
        ),
        "WorkerLaunchFailed",
    );
}

#[test]
fn resource_root_replaced_after_spawn_is_rejected_after_hello() {
    let tree = TempTree::new("root-replaced");
    assert_blocked_code(
        startup(&tree, &[parquet_worker("worker-rebind-root")]),
        "WorkerLaunchFailed",
    );
    let retained_old = tree.root.with_extension("retained-old");
    fs::remove_dir_all(retained_old).unwrap();
}

#[test]
fn shutdown_rejects_forged_stopped_nonzero_exit_and_hang_then_reaps() {
    for name in [
        "worker-bad-stopped",
        "worker-nonzero-stop",
        "worker-shutdown-hang",
    ] {
        let tree = TempTree::new(name);
        let StartupOutcome::Ready(started) = startup(&tree, &[parquet_worker(name)]) else {
            panic!("{name} did not reach its shutdown phase");
        };
        let error = started.shutdown().unwrap_err();
        assert_eq!(format!("{:?}", error.code), "WorkerShutdownFailure");
    }
}

#[test]
fn forced_shutdown_kills_the_owned_process_group_descendant() {
    let tree = TempTree::new("descendant");
    let name = "worker-descendant-hang";
    let StartupOutcome::Ready(started) = startup(&tree, &[parquet_worker(name)]) else {
        panic!("descendant probe did not reach Ready");
    };
    let pid_path = tree
        .root
        .join("packages/test.parquet.package/worker-descendant-hang.child-pid");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while !pid_path.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let child_pid = fs::read_to_string(pid_path)
        .unwrap()
        .parse::<libc::pid_t>()
        .unwrap();
    assert!(started.shutdown().is_err());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        let result = unsafe { libc::kill(child_pid, 0) };
        if result < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "worker descendant survived process-group cleanup"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn sha256(bytes: &[u8]) -> Sha256Digest {
    let digest = Sha256::digest(bytes);
    Sha256Digest(hex(&digest))
}

fn content_identity(artifact: &ArtifactFileDeclarationV1) -> Sha256Digest {
    let mut digest = Sha256::new();
    digest.update(b"prisena-format-artifact-content-v1\0");
    digest.update(1u64.to_be_bytes());
    for value in [
        artifact.artifact_id.as_bytes(),
        b"worker".as_slice(),
        artifact.path.as_bytes(),
        artifact.sha256.0.as_bytes(),
    ] {
        digest.update((value.len() as u64).to_be_bytes());
        digest.update(value);
    }
    digest.update(artifact.bytes.parse::<u64>().unwrap().to_be_bytes());
    digest.update(0o700u32.to_be_bytes());
    Sha256Digest(hex(&digest.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut value, "{byte:02x}").unwrap();
    }
    value
}

#[allow(dead_code)]
fn _assert_absolute(path: &Path) {
    assert!(path.is_absolute());
}
