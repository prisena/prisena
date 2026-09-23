use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, FormatWorkerRegistry, LocalSourceSelection, PrivateFormatPayload,
    ProcessWorkbenchRuntime, SelectedHostErrorCode,
};
use prisena_format_plugin_host::contract::grpc_wire::JobState;
use prisena_format_plugin_host::contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, MAX_ARTIFACT_FILES_PER_PACKAGE, OPERATION_CATALOG_ARTIFACT_ID_V1,
    PACKAGE_SCHEMA_V1, PlatformIdentity, PluginInventoryV1, RecognitionCandidateKind,
    RecognitionRuleV1, RecognizerDeclarationV1, SelectedPackageV1, SelectedWorkerDeclarationV1,
    SelectedWorkerOperationV1, Sha256Digest, SourceMode, StartupAdmissionDiagnosticCode,
    WorkerAvailabilityStatusV1, WorkerJobSettingsV1, WorkerLaunchPolicyV1, WorkerOpenReadPolicyV1,
    WorkerRecoveryStateV1, lifecycle_test_operation_catalog_v1,
    lifecycle_test_peer_operation_catalog_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    AvailabilityErrorCode, AvailabilitySupervisorConfig, ExplicitInventoryProvider,
    FormatCapabilitySupervisor, FrozenHostJobPolicy, HostCatalog, RecognitionOutcome,
    RecognitionRoot,
};
use sha2::{Digest, Sha256};

const SIDECAR: &str = env!("CARGO_BIN_EXE_prisena-format-plugin-test-sidecar");

struct InstalledInventory {
    _root: tempfile::TempDir,
    provider: ExplicitInventoryProvider,
    catalog: HostCatalog,
    root_path: PathBuf,
}

#[derive(Clone, Copy)]
struct WorkerSpec {
    entry_id: &'static str,
    display_name: &'static str,
    package_id: &'static str,
    worker_group_id: &'static str,
    executable_name: &'static str,
    format_id: &'static str,
    function_id: &'static str,
    query_function_id: &'static str,
    generate_function_id: &'static str,
    launch_policy: WorkerLaunchPolicyV1,
    peer_catalog: bool,
}

fn parquet_worker(
    executable_name: &'static str,
    launch_policy: WorkerLaunchPolicyV1,
) -> WorkerSpec {
    WorkerSpec {
        entry_id: "parquet-worker",
        display_name: "Parquet Worker",
        package_id: "test.parquet.package",
        worker_group_id: "test.parquet.worker",
        executable_name,
        format_id: "parquet",
        function_id: "parquet.recognize",
        query_function_id: "parquet.query",
        generate_function_id: "parquet.generate",
        launch_policy,
        peer_catalog: false,
    }
}

fn paimon_worker(executable_name: &'static str, launch_policy: WorkerLaunchPolicyV1) -> WorkerSpec {
    WorkerSpec {
        entry_id: "paimon-worker",
        display_name: "Paimon Worker",
        package_id: "zz.paimon.package",
        worker_group_id: "zz.paimon.worker",
        executable_name,
        format_id: "paimon",
        function_id: "paimon.recognize",
        query_function_id: "paimon.query",
        generate_function_id: "paimon.generate",
        launch_policy,
        peer_catalog: true,
    }
}

fn alternate_parquet_worker() -> WorkerSpec {
    WorkerSpec {
        entry_id: "parquet-alternate",
        display_name: "Alternate Parquet Worker",
        package_id: "test.parquet.alternate.package",
        worker_group_id: "test.parquet.alternate",
        ..parquet_worker("worker-parquet-alternate-good", WorkerLaunchPolicyV1::Lazy)
    }
}

fn install_inventory(workers: &[WorkerSpec], include_missing: bool) -> InstalledInventory {
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().to_path_buf();
    let platform = platform();
    let startup_contract = managed_startup_contract_identity_v1(&platform);
    let catalog = HostCatalog::managed().unwrap();
    let mut packages = Vec::new();
    for worker in workers {
        let package_directory = format!("packages/{}", worker.package_id);
        let executable_path = format!("{package_directory}/{}", worker.executable_name);
        let operation_catalog_path = format!("{package_directory}/operation-catalog.json");
        fs::create_dir_all(root.path().join(&package_directory)).unwrap();
        fs::copy(SIDECAR, root.path().join(&executable_path)).unwrap();
        fs::set_permissions(
            root.path().join(&executable_path),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        let executable_bytes = fs::read(root.path().join(&executable_path)).unwrap();
        let operation_catalog = if worker.peer_catalog {
            lifecycle_test_peer_operation_catalog_v1(&platform)
        } else {
            lifecycle_test_operation_catalog_v1(&platform)
        };
        let operation_catalog_bytes = serde_json::to_vec_pretty(&operation_catalog).unwrap();
        fs::write(
            root.path().join(&operation_catalog_path),
            &operation_catalog_bytes,
        )
        .unwrap();
        fs::set_permissions(
            root.path().join(&operation_catalog_path),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let executable = artifact(
            "worker.main",
            ArtifactFileRole::Worker,
            &executable_path,
            0o700,
            &executable_bytes,
        );
        let operation = artifact(
            OPERATION_CATALOG_ARTIFACT_ID_V1,
            ArtifactFileRole::PrivateSchema,
            &operation_catalog_path,
            0o644,
            &operation_catalog_bytes,
        );
        let format = catalog.format(worker.format_id).unwrap();
        let function = catalog.function(worker.function_id).unwrap();
        let query_function = catalog.function(worker.query_function_id).unwrap();
        let generate_function = catalog.function(worker.generate_function_id).unwrap();
        let mut compiled_private_roles = function.uses.clone();
        compiled_private_roles.extend(query_function.uses.clone());
        compiled_private_roles.extend(generate_function.uses.clone());
        compiled_private_roles.sort();
        compiled_private_roles.dedup();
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
                executable_path: executable_path.clone(),
            },
            artifact_files: vec![executable.clone(), operation.clone()],
            formats: vec![FormatContributionV1 {
                format_id: worker.format_id.into(),
                frontend_contract_sha256: format.frontend_contract_sha256.clone(),
                provided_functions: vec![
                    worker.generate_function_id.into(),
                    worker.query_function_id.into(),
                    worker.function_id.into(),
                ],
                source_modes: vec![SourceMode::LocalFd],
                recognizers: vec![recognizer(worker.format_id)],
            }],
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        let manifest_path = format!("{package_directory}/manifest.json");
        fs::write(root.path().join(&manifest_path), &manifest_bytes).unwrap();
        packages.push(SelectedPackageV1 {
            entry_id: worker.entry_id.into(),
            display_name: worker.display_name.into(),
            launch_policy: worker.launch_policy,
            manifest_path,
            expected_artifact: ArtifactIdentity {
                manifest_sha256: digest(&manifest_bytes),
                content_sha256: artifact_content_identity(&[executable, operation]),
            },
            selected_functions: vec![
                worker.generate_function_id.into(),
                worker.query_function_id.into(),
                worker.function_id.into(),
            ],
            expected_worker: Some(worker_expectation(
                worker,
                &operation_catalog,
                vec![executable_path, operation_catalog_path],
                executable_bytes.len() as u64 + operation_catalog_bytes.len() as u64,
            )),
        });
    }
    if include_missing {
        packages.push(SelectedPackageV1 {
            entry_id: "missing-worker".into(),
            display_name: "Missing Worker".into(),
            launch_policy: WorkerLaunchPolicyV1::Eager,
            manifest_path: "packages/missing/manifest.json".into(),
            expected_artifact: ArtifactIdentity {
                manifest_sha256: Sha256Digest("0".repeat(64)),
                content_sha256: Sha256Digest("0".repeat(64)),
            },
            selected_functions: vec![
                "paimon.generate".into(),
                "paimon.query".into(),
                "paimon.recognize".into(),
            ],
            expected_worker: Some(worker_expectation(
                &paimon_worker("worker-missing", WorkerLaunchPolicyV1::Eager),
                &lifecycle_test_peer_operation_catalog_v1(&platform),
                vec![
                    "packages/missing/worker-missing".into(),
                    "packages/missing/operation-catalog.json".into(),
                ],
                1,
            )),
        });
    }
    let inventory = PluginInventoryV1 {
        schema_version: INVENTORY_SCHEMA_V1.into(),
        startup_contract: startup_contract.clone(),
        function_catalog_sha256: catalog.sha256().clone(),
        packages,
    };
    fs::write(
        root.path().join("inventory.json"),
        serde_json::to_vec_pretty(&inventory).unwrap(),
    )
    .unwrap();
    let provider = ExplicitInventoryProvider::new(
        root_path.clone(),
        "inventory.json".into(),
        startup_contract,
        catalog.sha256().clone(),
        platform,
    );
    InstalledInventory {
        _root: root,
        provider,
        catalog,
        root_path,
    }
}

fn worker_expectation(
    worker: &WorkerSpec,
    operation_catalog: &prisena_format_plugin_host::contract::OperationCatalogV1,
    mut artifact_paths: Vec<String>,
    artifact_bytes: u64,
) -> SelectedWorkerDeclarationV1 {
    artifact_paths.sort();
    SelectedWorkerDeclarationV1 {
        package_id: worker.package_id.into(),
        worker_group_id: worker.worker_group_id.into(),
        format_ids: vec![worker.format_id.into()],
        inspection_target_kinds: operation_catalog.inspection_target_kinds.clone(),
        provided_function_ids: vec![
            worker.generate_function_id.into(),
            worker.query_function_id.into(),
            worker.function_id.into(),
        ],
        operations: operation_catalog
            .operations
            .iter()
            .map(|operation| SelectedWorkerOperationV1 {
                operation_key: operation.operation_key.clone(),
                function_id: operation.function_id.clone(),
                class: operation.class,
            })
            .collect(),
        artifact_paths,
        artifact_file_count: 2,
        artifact_total_bytes: artifact_bytes.to_string(),
        recognition_rule_count: 1,
        recognition_magic_bytes: 0,
    }
}

fn rewrite_inventory(root: &Path, rewrite: impl FnOnce(&mut PluginInventoryV1)) {
    let path = root.join("inventory.json");
    let mut inventory: PluginInventoryV1 =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    rewrite(&mut inventory);
    fs::write(path, serde_json::to_vec_pretty(&inventory).unwrap()).unwrap();
}

#[test]
fn cold_source_acceptance_keeps_its_validated_provider_through_lazy_start_and_publication() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy),
            alternate_parquet_worker(),
        ],
        false,
    );
    let source_path = installed.root_path.join("cold.parquet");
    fs::write(&source_path, b"PAR1cold source authority fixturePAR1").unwrap();
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let selected_a = supervisor
        .resolve_operation_for_provider("test.parquet.worker", "lifecycle.open")
        .unwrap();
    let selected_b = supervisor
        .resolve_operation_for_provider("test.parquet.alternate", "lifecycle.open")
        .unwrap();
    let registry = Arc::new(FormatWorkerRegistry::default());
    let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
    let workbench = process.create_workbench("window-cold-provider").unwrap();
    let source_reference = workbench
        .accept_local_source_qualified(
            &selected_a,
            "open-cold-a",
            LocalSourceSelection::StandaloneFile(&source_path),
        )
        .unwrap();
    let target = FormatJobTarget::Opening {
        open_request_id: "open-cold-a".into(),
    };
    assert_eq!(
        workbench
            .accepted_operation_selection("lifecycle.open", &target)
            .unwrap(),
        Some(selected_a.clone())
    );
    assert!(registry.operation_descriptor("lifecycle.open").is_none());
    assert!(supervisor.ready_connections().is_empty());
    assert_eq!(workbench.ownership_snapshot().jobs, 0);
    assert_eq!(workbench.ownership_snapshot().sessions, 0);

    // This second accepted source is closed before either provider starts.
    workbench
        .accept_local_source_qualified(
            &selected_a,
            "open-cold-closed",
            LocalSourceSelection::StandaloneFile(&source_path),
        )
        .unwrap();
    let closed_target = FormatJobTarget::Opening {
        open_request_id: "open-cold-closed".into(),
    };
    assert!(workbench.close_opening("open-cold-closed").unwrap());
    supervisor.start();
    wait_directory(&supervisor, |directory| {
        directory
            .workers
            .iter()
            .all(|worker| worker.status == WorkerAvailabilityStatusV1::NotStarted)
    });

    // Register B first: a bare operation-key lookup would incorrectly pick B.
    let request_b = supervisor
        .begin_validated_operation_request(&selected_b, "window-peer")
        .unwrap();
    let ready_b = supervisor.wait_for_request(&request_b).unwrap();
    registry
        .register_connection(
            ready_b.worker_group_id.clone(),
            ready_b.entry_reference.clone(),
            ready_b.epoch_reference.clone(),
            Arc::clone(&ready_b.connection),
        )
        .unwrap();
    assert_eq!(
        workbench
            .operation_provider("lifecycle.open", &target)
            .unwrap(),
        selected_a.worker_group_id()
    );
    let frozen = workbench
        .accepted_operation_selection("lifecycle.open", &target)
        .unwrap()
        .unwrap();
    assert_eq!(frozen, selected_a);
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    assert_eq!(
        workbench
            .prepare_job(
                "lifecycle.open",
                &target,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                policy,
            )
            .unwrap_err()
            .code,
        SelectedHostErrorCode::UnknownOperation
    );
    assert!(
        workbench
            .accepted_operation_selection("lifecycle.open", &closed_target)
            .is_err()
    );
    assert!(
        workbench
            .operation_provider("lifecycle.open", &closed_target)
            .is_err()
    );
    assert!(
        worker(&supervisor.read_directory().unwrap(), "parquet-worker")
            .epoch_reference
            .is_none()
    );

    let request_a = supervisor
        .begin_validated_operation_request(&frozen, workbench.window_id())
        .unwrap();
    let ready_a = supervisor.wait_for_request(&request_a).unwrap();
    registry
        .register_connection(
            ready_a.worker_group_id.clone(),
            ready_a.entry_reference.clone(),
            ready_a.epoch_reference.clone(),
            Arc::clone(&ready_a.connection),
        )
        .unwrap();
    let submitted = workbench
        .submit_job(
            "lifecycle.open",
            &target,
            PrivateFormatPayload::new(br#"{"value":"frozen-provider-a"}"#.to_vec()).unwrap(),
            policy,
        )
        .unwrap();
    let job_id = submitted.job_id.unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let reference = loop {
        let snapshot = workbench.poll_job(&job_id).unwrap().unwrap();
        match JobState::try_from(snapshot.state).unwrap() {
            JobState::Succeeded => break snapshot.result.unwrap(),
            JobState::Failed | JobState::Canceled => {
                panic!("cold Open failed: {:?}", snapshot.failure)
            }
            _ => {
                assert!(Instant::now() < deadline, "cold Open did not finish");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    };
    let result = workbench.fetch_result(&job_id).unwrap().unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(payload["value"], "frozen-provider-a");
    let attachment = workbench
        .accept_decoded_result(&job_id, reference)
        .unwrap()
        .attachment
        .unwrap();
    assert_eq!(
        attachment.worker.worker_group_id,
        selected_a.worker_group_id()
    );
    assert_eq!(attachment.worker.epoch_reference, ready_a.epoch_reference);
    assert_eq!(attachment.source_reference, source_reference);
    assert_eq!(workbench.ownership_snapshot().sessions, 1);
    assert!(
        workbench
            .prepare_job(
                "lifecycle.open",
                &closed_target,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                policy,
            )
            .is_err()
    );
    assert!(ready_b.connection.is_live());
    workbench.fence();
    workbench.shutdown().unwrap();
    supervisor.shutdown();
}

#[test]
fn same_format_providers_freeze_qualified_startup_and_isolate_loss() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy),
            alternate_parquet_worker(),
        ],
        false,
    );
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    // Selection is trusted inventory validation, not artifact readiness or launch.
    let first = supervisor
        .resolve_operation_for_provider("test.parquet.worker", "lifecycle.open")
        .unwrap();
    let second = supervisor
        .resolve_operation_for_provider("test.parquet.alternate", "lifecycle.open")
        .unwrap();
    assert_ne!(first, second);
    assert_eq!(first.function_id(), "parquet.recognize");
    assert_eq!(first.operation_key(), second.operation_key());
    assert_eq!(
        supervisor
            .resolve_operation("lifecycle.open")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::AmbiguousProvider
    );
    assert_eq!(
        supervisor
            .begin_operation_request("lifecycle.open", "window-bare")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::AmbiguousProvider
    );
    assert_eq!(
        supervisor
            .begin_function_request("parquet.recognize", "window-bare")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::AmbiguousProvider
    );
    assert!(supervisor.ready_connections().is_empty());
    let a = supervisor
        .begin_validated_operation_request(&first, "window-a")
        .unwrap();
    let a_peer = supervisor
        .begin_validated_operation_request(&first, "window-a-peer")
        .unwrap();
    let b = supervisor
        .begin_validated_operation_request(&second, "window-b")
        .unwrap();
    supervisor.start();
    let ready_a = supervisor.wait_for_request(&a).unwrap();
    let ready_a_peer = supervisor.wait_for_request(&a_peer).unwrap();
    let ready_b = supervisor.wait_for_request(&b).unwrap();
    assert_eq!(ready_a.worker_group_id, first.worker_group_id());
    assert_eq!(ready_b.worker_group_id, second.worker_group_id());
    assert_eq!(ready_a.epoch_reference, ready_a_peer.epoch_reference);
    assert!(Arc::ptr_eq(&ready_a.connection, &ready_a_peer.connection));
    assert_ne!(ready_a.epoch_reference, ready_b.epoch_reference);
    assert_ne!(
        ready_a.connection.process_epoch(),
        ready_b.connection.process_epoch()
    );
    let directory = supervisor.read_directory().unwrap();
    let owners = directory
        .implementations
        .iter()
        .filter(|implementation| implementation.operation_key == "lifecycle.open")
        .map(|implementation| implementation.entry_reference.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(owners.len(), 2);
    ready_a.connection.abort();
    let failed = wait_directory(&supervisor, |directory| {
        let entry = worker(directory, "parquet-worker");
        entry.status == WorkerAvailabilityStatusV1::Failed
            && entry.recovery == WorkerRecoveryStateV1::Retryable
    });
    assert_eq!(
        worker(&failed, "parquet-alternate").status,
        WorkerAvailabilityStatusV1::Ready
    );
    assert!(ready_b.connection.is_live());
    assert_eq!(
        supervisor
            .resolve_operation("lifecycle.open")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::AmbiguousProvider
    );
    assert_eq!(
        supervisor
            .begin_validated_operation_request(&first, "window-no-replay")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::Unavailable
    );
    let request_b = supervisor
        .begin_function_request_for_provider(
            "test.parquet.alternate",
            "parquet.recognize",
            "window-b-new",
        )
        .unwrap();
    assert_eq!(
        supervisor
            .wait_for_request(&request_b)
            .unwrap()
            .epoch_reference,
        ready_b.epoch_reference
    );
    let failed_a = worker(&failed, "parquet-worker");
    supervisor
        .retry_failed_entry(
            &failed_a.entry_reference,
            failed_a.state_revision.parse().unwrap(),
        )
        .unwrap();
    let recovered = supervisor
        .begin_validated_operation_request(&first, "window-explicit-reopen")
        .unwrap();
    let recovered = supervisor.wait_for_request(&recovered).unwrap();
    assert_ne!(recovered.epoch_reference, ready_a.epoch_reference);
    assert_eq!(recovered.worker_group_id, first.worker_group_id());
    assert!(ready_b.connection.is_live());
    supervisor.shutdown();
}

#[test]
fn qualified_selection_rejects_unselected_operations_and_other_inventory() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy)],
        false,
    );
    let original =
        FormatCapabilitySupervisor::new(installed.provider.clone(), installed.catalog.clone());
    let selection = original
        .resolve_operation_for_provider("test.parquet.worker", "lifecycle.open")
        .unwrap();
    assert!(original.declares_function_for_provider("test.parquet.worker", "parquet.recognize"));
    assert_eq!(
        original
            .resolve_function_for_provider("test.parquet.worker", "parquet.query")
            .unwrap(),
        original
            .resolve_operation_for_provider("test.parquet.worker", "lifecycle.query")
            .unwrap()
    );
    assert_eq!(
        original
            .resolve_function_for_provider("test.parquet.worker", "parquet.recognize")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::AmbiguousProvider
    );
    let other =
        FormatCapabilitySupervisor::new(installed.provider.clone(), installed.catalog.clone());
    assert_eq!(
        other
            .begin_validated_operation_request(&selection, "window")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::SelectionMismatch
    );
    assert_eq!(
        original
            .resolve_operation_for_provider("unknown-provider", "lifecycle.open")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::UnknownFunction
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        inventory.packages[0]
            .selected_functions
            .retain(|id| id != "parquet.query");
    });
    let subset = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    assert_eq!(
        subset
            .resolve_operation_for_provider("test.parquet.worker", "lifecycle.query")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::UnknownFunction
    );
    assert!(!subset.declares_function_for_provider("test.parquet.worker", "parquet.query"));
    assert_eq!(
        subset
            .resolve_function_for_provider("test.parquet.worker", "parquet.query")
            .unwrap_err()
            .code,
        AvailabilityErrorCode::UnknownFunction
    );
    assert!(original.ready_connections().is_empty());
    assert!(other.ready_connections().is_empty());
    assert!(subset.ready_connections().is_empty());
    original.shutdown();
    other.shutdown();
    subset.shutdown();
}

#[test]
fn duplicate_provider_and_cross_provider_prerequisites_are_rejected() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy),
            alternate_parquet_worker(),
        ],
        false,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        inventory.packages[1]
            .expected_worker
            .as_mut()
            .unwrap()
            .worker_group_id = "test.parquet.worker".into();
    });
    let duplicate = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = duplicate.read_directory().unwrap();
    assert!(
        directory
            .workers
            .iter()
            .all(|worker| worker.status == WorkerAvailabilityStatusV1::Failed)
    );
    assert!(directory.workers.iter().all(|worker| {
        worker
            .diagnostics
            .iter()
            .any(|d| d.code == StartupAdmissionDiagnosticCode::DuplicateWorkerGroup)
    }));
    duplicate.shutdown();

    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy),
            alternate_parquet_worker(),
        ],
        false,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        // A's Open cannot borrow B's recognition prerequisite.
        inventory.packages[0].selected_functions = vec!["parquet.open".into()];
        inventory.packages[0]
            .expected_worker
            .as_mut()
            .unwrap()
            .provided_function_ids
            .push("parquet.open".into());
    });
    let split = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = split.read_directory().unwrap();
    assert_eq!(
        worker(&directory, "parquet-worker").status,
        WorkerAvailabilityStatusV1::Failed
    );
    assert!(
        worker(&directory, "parquet-worker")
            .diagnostics
            .iter()
            .any(|d| d.code == StartupAdmissionDiagnosticCode::CrossProviderRequirement)
    );
    assert_eq!(
        worker(&directory, "parquet-alternate").status,
        WorkerAvailabilityStatusV1::Checking
    );
    split.shutdown();
}

#[test]
fn one_same_format_provider_catalog_mismatch_does_not_reject_its_peer() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy),
            alternate_parquet_worker(),
        ],
        false,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        // The independently verified operation catalog must reproduce this
        // expected declaration; a peer's valid same-format catalog cannot do so.
        inventory.packages[0]
            .expected_worker
            .as_mut()
            .unwrap()
            .operations[0]
            .operation_key = "mismatched.operation".into();
    });
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    supervisor.start();
    let directory = wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::Failed
            && worker(directory, "parquet-alternate").status
                == WorkerAvailabilityStatusV1::NotStarted
    });
    assert!(
        worker(&directory, "parquet-worker")
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code
                == StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch)
    );
    assert!(
        directory
            .implementations
            .iter()
            .all(|implementation| implementation.entry_reference
                == worker(&directory, "parquet-alternate").entry_reference)
    );
    let selected = supervisor
        .resolve_operation_for_provider("test.parquet.alternate", "lifecycle.open")
        .unwrap();
    let request = supervisor
        .begin_validated_operation_request(&selected, "window-peer")
        .unwrap();
    assert_eq!(
        supervisor
            .wait_for_request(&request)
            .unwrap()
            .worker_group_id,
        "test.parquet.alternate"
    );
    supervisor.shutdown();
}

#[test]
fn independent_failure_keeps_lazy_recognition_and_coalesces_cross_window_start() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy)],
        true,
    );
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    supervisor.set_directory_listener(move |event| captured.lock().unwrap().push(event));
    supervisor.start();

    let directory = wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::NotStarted
            && worker(directory, "missing-worker").status == WorkerAvailabilityStatusV1::Failed
    });
    assert!(directory.workers.len() <= 32);
    assert!(directory.implementations.len() <= 512);
    assert!(
        directory.root.diagnostics.len()
            + directory
                .workers
                .iter()
                .map(|entry| entry.diagnostics.len())
                .sum::<usize>()
            <= 64
    );
    assert!(serde_json::to_vec(&directory).unwrap().len() <= 1024 * 1024);
    let missing = worker(&directory, "missing-worker");
    assert_eq!(missing.recovery, WorkerRecoveryStateV1::Retryable);
    assert_eq!(missing.diagnostics.len(), 1);
    assert_eq!(missing.diagnostics[0].subject, "missing-worker");
    assert_eq!(
        missing.diagnostics[0].code,
        StartupAdmissionDiagnosticCode::ManifestUnavailable
    );
    assert!(missing.verified_package_id.is_none());
    assert!(missing.verified_function_ids.is_empty());
    let parquet = worker(&directory, "parquet-worker");
    assert!(parquet.epoch_reference.is_none());
    assert!(!directory.implementations.is_empty());

    fs::write(installed.root_path.join("sample.parquet"), b"candidate").unwrap();
    let recognition_root = RecognitionRoot::open_authorized(&installed.root_path).unwrap();
    assert!(matches!(
        supervisor
            .recognition_catalog()
            .recognize_relative(&recognition_root, Path::new("sample.parquet")),
        RecognitionOutcome::Recognized { ref format_id, .. } if format_id == "parquet"
    ));
    assert!(supervisor.ready_connections().is_empty());

    let first = supervisor
        .begin_function_request("parquet.recognize", "window-a")
        .unwrap();
    let second = supervisor
        .begin_function_request("parquet.recognize", "window-b")
        .unwrap();
    let first_supervisor = supervisor.clone();
    let first_request = first.clone();
    let first_wait =
        std::thread::spawn(move || first_supervisor.wait_for_request(&first_request).unwrap());
    let second_supervisor = supervisor.clone();
    let second_request = second.clone();
    let second_wait =
        std::thread::spawn(move || second_supervisor.wait_for_request(&second_request).unwrap());
    let first_ready = first_wait.join().unwrap();
    let second_ready = second_wait.join().unwrap();
    assert_eq!(first_ready.epoch_reference, second_ready.epoch_reference);
    assert!(Arc::ptr_eq(
        &first_ready.connection,
        &second_ready.connection
    ));
    assert_eq!(supervisor.ready_connections().len(), 1);

    let canceled = supervisor
        .begin_function_request("parquet.recognize", "window-c")
        .unwrap();
    assert_eq!(supervisor.cancel_owner("window-c"), 1);
    let canceled_error = match supervisor.wait_for_request(&canceled) {
        Ok(_) => panic!("canceled request unexpectedly acquired a worker"),
        Err(error) => error,
    };
    assert_eq!(canceled_error.code, AvailabilityErrorCode::Canceled);

    let revisions = events
        .lock()
        .unwrap()
        .iter()
        .map(|event| event.revision.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    assert!(revisions.windows(2).all(|pair| pair[0] < pair[1]));
    supervisor.shutdown();
}

#[test]
fn lane_loss_is_isolated_retry_mints_a_fresh_epoch_and_shutdown_reaps_peer_group() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager),
            paimon_worker("worker-peer-descendant-hang", WorkerLaunchPolicyV1::Eager),
        ],
        false,
    );
    let child_pid_path = installed
        .root_path
        .join("packages/zz.paimon.package/worker-peer-descendant-hang.child-pid");
    let supervisor = FormatCapabilitySupervisor::with_config(
        installed.provider,
        installed.catalog,
        AvailabilitySupervisorConfig::default(),
    );
    supervisor.start();
    let ready = wait_directory(&supervisor, |directory| {
        directory
            .workers
            .iter()
            .all(|entry| entry.status == WorkerAvailabilityStatusV1::Ready)
    });
    let old_epoch = worker(&ready, "parquet-worker")
        .epoch_reference
        .clone()
        .unwrap();
    let request = supervisor
        .begin_function_request("parquet.recognize", "window-a")
        .unwrap();
    let connection = supervisor.wait_for_request(&request).unwrap().connection;
    let old_waiter = supervisor
        .begin_function_request("parquet.recognize", "window-stale")
        .unwrap();
    connection.abort();

    let failed = wait_directory(&supervisor, |directory| {
        let parquet = worker(directory, "parquet-worker");
        parquet.status == WorkerAvailabilityStatusV1::Failed
            && parquet.recovery == WorkerRecoveryStateV1::Retryable
    });
    assert_eq!(
        worker(&failed, "paimon-worker").status,
        WorkerAvailabilityStatusV1::Ready
    );
    let failed_parquet = worker(&failed, "parquet-worker");
    assert!(!failed_parquet.verified_function_ids.is_empty());
    let failed_revision = failed_parquet.state_revision.parse::<u64>().unwrap();
    supervisor
        .retry_failed_entry(&failed_parquet.entry_reference, failed_revision)
        .unwrap();
    let old_error = match supervisor.wait_for_request(&old_waiter) {
        Ok(_) => panic!("a waiter from the failed attempt acquired the replacement epoch"),
        Err(error) => error,
    };
    assert_eq!(old_error.code, AvailabilityErrorCode::Unavailable);
    assert_eq!(
        supervisor
            .retry_failed_entry(&failed_parquet.entry_reference, failed_revision)
            .unwrap_err()
            .code,
        AvailabilityErrorCode::StaleStateRevision
    );
    let retried = wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::Ready
    });
    let new_epoch = worker(&retried, "parquet-worker")
        .epoch_reference
        .clone()
        .unwrap();
    assert_ne!(old_epoch, new_epoch);
    assert_eq!(
        worker(&retried, "paimon-worker").status,
        WorkerAvailabilityStatusV1::Ready
    );

    wait_until(|| child_pid_path.exists());
    let child_pid = fs::read_to_string(&child_pid_path)
        .unwrap()
        .parse::<libc::pid_t>()
        .unwrap();
    supervisor.shutdown();
    wait_until(|| {
        (unsafe { libc::kill(child_pid, 0) }) < 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    });
    let stopped = supervisor.read_directory().unwrap();
    assert!(
        stopped
            .workers
            .iter()
            .all(|entry| entry.status == WorkerAvailabilityStatusV1::Stopping)
    );
}

#[test]
fn cancellation_fences_waiters_during_initial_check_first_use_and_starting() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Lazy)],
        false,
    );
    let supervisor = FormatCapabilitySupervisor::with_config(
        installed.provider,
        installed.catalog,
        AvailabilitySupervisorConfig {
            verification_start_delay: Duration::from_millis(150),
            ..AvailabilitySupervisorConfig::default()
        },
    );
    let initial = supervisor
        .begin_operation_request("lifecycle.open", "window-initial")
        .unwrap();
    assert_eq!(supervisor.cancel_owner("window-initial"), 1);
    supervisor.start();
    assert_eq!(
        supervisor.wait_for_request(&initial).unwrap_err().code,
        AvailabilityErrorCode::Canceled
    );
    wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::NotStarted
    });

    let first_use = supervisor
        .begin_function_request("parquet.recognize", "window-first-use")
        .unwrap();
    wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::Checking
    });
    assert_eq!(supervisor.cancel_owner("window-first-use"), 1);
    assert_eq!(
        supervisor.wait_for_request(&first_use).unwrap_err().code,
        AvailabilityErrorCode::Canceled
    );
    wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::NotStarted
    });
    assert!(supervisor.ready_connections().is_empty());
    supervisor.shutdown();

    let installed = install_inventory(
        &[paimon_worker(
            "worker-peer-paimon-slow-good",
            WorkerLaunchPolicyV1::Lazy,
        )],
        false,
    );
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    supervisor.start();
    wait_directory(&supervisor, |directory| {
        worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::NotStarted
    });
    let starting = supervisor
        .begin_function_request("paimon.recognize", "window-starting")
        .unwrap();
    wait_directory(&supervisor, |directory| {
        worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::Starting
    });
    assert_eq!(supervisor.cancel_owner("window-starting"), 1);
    assert_eq!(
        supervisor.wait_for_request(&starting).unwrap_err().code,
        AvailabilityErrorCode::Canceled
    );
    wait_directory(&supervisor, |directory| {
        worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::Ready
    });
    supervisor.shutdown();
}

#[test]
fn independently_verified_eager_entry_does_not_wait_for_slow_peer_artifacts() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager),
            paimon_worker("worker-peer-good", WorkerLaunchPolicyV1::Eager),
        ],
        false,
    );
    let supervisor = FormatCapabilitySupervisor::with_config(
        installed.provider,
        installed.catalog,
        AvailabilitySupervisorConfig {
            verification_start_delay: Duration::from_millis(1_500),
            verification_delay_entry_id: Some("paimon-worker"),
            ..AvailabilitySupervisorConfig::default()
        },
    );
    supervisor.start();
    let independent = wait_directory(&supervisor, |directory| {
        worker(directory, "parquet-worker").status == WorkerAvailabilityStatusV1::Ready
            && worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::Checking
    });
    assert_eq!(
        worker(&independent, "parquet-worker").status,
        WorkerAvailabilityStatusV1::Ready
    );
    wait_directory(&supervisor, |directory| {
        worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::Ready
    });
    supervisor.shutdown();
}

#[test]
fn trusted_ownership_collision_implicates_a_missing_package_before_any_launch() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager)],
        true,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        let package_id = inventory.packages[0]
            .expected_worker
            .as_ref()
            .unwrap()
            .package_id
            .clone();
        inventory.packages[1]
            .expected_worker
            .as_mut()
            .unwrap()
            .package_id = package_id;
    });
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = supervisor.read_directory().unwrap();
    assert_eq!(
        worker(&directory, "parquet-worker").status,
        WorkerAvailabilityStatusV1::Failed
    );
    assert_eq!(
        worker(&directory, "missing-worker").status,
        WorkerAvailabilityStatusV1::Failed
    );
    assert!(
        directory
            .workers
            .iter()
            .all(|entry| entry.epoch_reference.is_none())
    );
    supervisor.start();
    assert_eq!(supervisor.read_directory().unwrap(), directory);
}

#[test]
fn trusted_case_folded_artifact_collision_implicates_a_missing_package_before_any_launch() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager)],
        true,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        let valid_artifact_path = inventory.packages[0]
            .expected_worker
            .as_ref()
            .unwrap()
            .artifact_paths[0]
            .clone();
        let package_directory = Path::new(&inventory.packages[0].manifest_path)
            .parent()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let colliding_file_name = Path::new(&valid_artifact_path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_ascii_uppercase();
        inventory.packages[1].manifest_path = format!("{package_directory}/missing-manifest.json");
        inventory.packages[1]
            .expected_worker
            .as_mut()
            .unwrap()
            .artifact_paths = vec![
            format!("{package_directory}/{colliding_file_name}"),
            format!("{package_directory}/missing-operation-catalog.json"),
        ];
    });
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = supervisor.read_directory().unwrap();
    for entry_id in ["parquet-worker", "missing-worker"] {
        let entry = worker(&directory, entry_id);
        assert_eq!(entry.status, WorkerAvailabilityStatusV1::Failed);
        assert_eq!(
            entry.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::DuplicateArtifactPath
        );
        assert!(entry.epoch_reference.is_none());
    }
    supervisor.start();
    assert_eq!(supervisor.read_directory().unwrap(), directory);
}

#[test]
fn trusted_aggregate_bound_failure_blocks_every_worker_even_when_a_manifest_is_missing() {
    let installed = install_inventory(
        &[
            parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager),
            paimon_worker("worker-peer-good", WorkerLaunchPolicyV1::Eager),
        ],
        true,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        for package in &mut inventory.packages {
            package
                .expected_worker
                .as_mut()
                .unwrap()
                .artifact_file_count = MAX_ARTIFACT_FILES_PER_PACKAGE;
        }
    });
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = supervisor.read_directory().unwrap();
    assert_eq!(
        directory.root.status,
        prisena_format_plugin_host::contract::CapabilityDirectoryRootStatusV1::Failed
    );
    assert!(directory.workers.iter().all(|entry| {
        entry.status == WorkerAvailabilityStatusV1::Failed && entry.epoch_reference.is_none()
    }));
    supervisor.start();
    assert_eq!(supervisor.read_directory().unwrap(), directory);
}

#[test]
fn incomplete_trusted_graph_is_root_scoped_and_never_starts_a_valid_peer() {
    let installed = install_inventory(
        &[parquet_worker("worker-good", WorkerLaunchPolicyV1::Eager)],
        true,
    );
    rewrite_inventory(&installed.root_path, |inventory| {
        inventory.packages[1].expected_worker = None;
    });
    let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
    let directory = supervisor.read_directory().unwrap();
    assert_eq!(
        directory.root.status,
        prisena_format_plugin_host::contract::CapabilityDirectoryRootStatusV1::Failed
    );
    assert!(directory.workers.iter().all(|entry| {
        entry.status == WorkerAvailabilityStatusV1::Failed && entry.epoch_reference.is_none()
    }));
    supervisor.start();
    assert_eq!(supervisor.read_directory().unwrap(), directory);
}

#[test]
fn hello_and_process_failures_each_leave_the_peer_ready() {
    for (executable_name, expected_recovery) in [
        ("worker-bad-hello", WorkerRecoveryStateV1::RepairRequired),
        ("worker-exit-after-ready", WorkerRecoveryStateV1::Retryable),
    ] {
        let installed = install_inventory(
            &[
                parquet_worker(executable_name, WorkerLaunchPolicyV1::Eager),
                paimon_worker("worker-peer-good", WorkerLaunchPolicyV1::Eager),
            ],
            false,
        );
        let supervisor = FormatCapabilitySupervisor::new(installed.provider, installed.catalog);
        supervisor.start();
        let directory = wait_directory(&supervisor, |directory| {
            let failed = worker(directory, "parquet-worker");
            failed.status == WorkerAvailabilityStatusV1::Failed
                && failed.recovery == expected_recovery
                && worker(directory, "paimon-worker").status == WorkerAvailabilityStatusV1::Ready
        });
        assert_eq!(worker(&directory, "paimon-worker").diagnostics, Vec::new());
        supervisor.shutdown();
    }
}

fn worker<'a>(
    directory: &'a prisena_format_plugin_host::contract::FormatCapabilityDirectoryV1,
    entry_id: &str,
) -> &'a prisena_format_plugin_host::contract::WorkerCapabilityEntryV1 {
    directory
        .workers
        .iter()
        .find(|entry| entry.entry_id == entry_id)
        .unwrap()
}

fn wait_directory(
    supervisor: &FormatCapabilitySupervisor,
    predicate: impl Fn(&prisena_format_plugin_host::contract::FormatCapabilityDirectoryV1) -> bool,
) -> prisena_format_plugin_host::contract::FormatCapabilityDirectoryV1 {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let directory = supervisor.read_directory().unwrap();
        if predicate(&directory) {
            return directory;
        }
        assert!(
            Instant::now() < deadline,
            "directory did not reach expected state: {directory:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until(predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < deadline, "condition did not become true");
        std::thread::sleep(Duration::from_millis(10));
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

fn platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn artifact(
    artifact_id: &str,
    role: ArtifactFileRole,
    path: &str,
    mode: u32,
    bytes: &[u8],
) -> ArtifactFileDeclarationV1 {
    ArtifactFileDeclarationV1 {
        artifact_id: artifact_id.into(),
        role,
        path: path.into(),
        bytes: bytes.len().to_string(),
        unix_mode: format!("{mode:04o}"),
        sha256: digest(bytes),
    }
}

fn artifact_content_identity(artifacts: &[ArtifactFileDeclarationV1]) -> Sha256Digest {
    let mut artifacts = artifacts.iter().collect::<Vec<_>>();
    artifacts.sort_by(|left, right| left.path.cmp(&right.path));
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update((artifacts.len() as u64).to_be_bytes());
    for artifact in artifacts {
        let role = match artifact.role {
            ArtifactFileRole::Worker => "worker",
            ArtifactFileRole::PrivateSchema => "privateSchema",
            ArtifactFileRole::Resource => "resource",
            ArtifactFileRole::Notice => "notice",
            ArtifactFileRole::Provenance => "provenance",
        };
        for value in [
            artifact.artifact_id.as_bytes(),
            role.as_bytes(),
            artifact.path.as_bytes(),
            artifact.sha256.0.as_bytes(),
        ] {
            material.update((value.len() as u64).to_be_bytes());
            material.update(value);
        }
        material.update(artifact.bytes.parse::<u64>().unwrap().to_be_bytes());
        material.update(
            u32::from_str_radix(&artifact.unix_mode, 8)
                .unwrap()
                .to_be_bytes(),
        );
    }
    Sha256Digest(format!("{:x}", material.finalize()))
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}
