use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, OPERATION_CATALOG_ARTIFACT_ID_V1, PACKAGE_SCHEMA_V1, PlatformIdentity,
    PluginInventoryV1, RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1,
    SelectedPackageV1, Sha256Digest, SourceMode,
    grpc::{BULK_ENCODED_MESSAGE_BYTES, MAX_TRANSFER_OBJECT_BYTES},
    grpc_wire::{AckDisposition, TransferChunk},
    lifecycle_test_operation_catalog_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, FunctionRuntimeStatus, HostCatalog, StartedInventory,
    StartupOutcome, WorkerConnectionError, start_inventory_with_operations,
};
use sha2::{Digest, Sha256};

const PACKAGE_DIRECTORY: &str = "packages/lifecycle-test";
const MANIFEST_PATH: &str = "packages/lifecycle-test/manifest.json";
const OPERATION_CATALOG_PATH: &str = "packages/lifecycle-test/operation-catalog.json";

#[test]
fn supervised_sidecar_uses_bounded_grpc_lanes_without_replacement() {
    let (_root, started) = started_sidecar("worker-good");
    let connections = started.worker_connections();
    assert_eq!(connections.len(), 1);
    let connection = &connections[0].1;

    assert_eq!(connection.operation_declarations().len(), 5);
    assert_eq!(
        connection.pending_job_probe().unwrap(),
        tonic::Code::Unimplemented
    );
    connection.poll_transport().unwrap();
    assert_eq!(
        connection.oversized_control_probe().unwrap(),
        tonic::Code::OutOfRange
    );

    let input = vec![0x5a; 128 * 1024];
    let input_sha256 = Sha256::digest(&input).to_vec();
    assert_eq!(
        connection
            .stage_transport_input(vec![TransferChunk {
                context: None,
                transfer_id: Some("input-1".into()),
                ordinal: 0,
                offset: 0,
                encoded_total: input.len() as u64,
                payload: input,
                final_chunk: true,
                object_sha256: input_sha256,
            }])
            .unwrap(),
        1
    );
    assert_eq!(
        connection
            .stage_transport_input(vec![TransferChunk {
                context: None,
                transfer_id: Some("input-incomplete".into()),
                ordinal: 0,
                offset: 0,
                encoded_total: 2,
                payload: vec![1],
                final_chunk: true,
                object_sha256: Sha256::digest([1]).to_vec(),
            }])
            .unwrap_err(),
        WorkerConnectionError::ProtocolFailure
    );
    assert_eq!(
        connection
            .stage_transport_input(vec![TransferChunk {
                context: None,
                transfer_id: Some("input-declared-too-large".into()),
                ordinal: 0,
                offset: 0,
                encoded_total: MAX_TRANSFER_OBJECT_BYTES + 1,
                payload: vec![1],
                final_chunk: false,
                object_sha256: Sha256::digest([1]).to_vec(),
            }])
            .unwrap_err(),
        WorkerConnectionError::ProtocolFailure
    );
    assert_eq!(
        connection
            .stage_transport_input(vec![TransferChunk {
                context: None,
                transfer_id: Some("input-bad-digest".into()),
                ordinal: 0,
                offset: 0,
                encoded_total: 1,
                payload: vec![1],
                final_chunk: true,
                object_sha256: vec![0; 32],
            }])
            .unwrap_err(),
        WorkerConnectionError::ProtocolFailure
    );
    let oversized = vec![0x5a; BULK_ENCODED_MESSAGE_BYTES];
    assert_eq!(
        connection
            .stage_transport_input(vec![TransferChunk {
                context: None,
                transfer_id: Some("input-oversized".into()),
                ordinal: 0,
                offset: 0,
                encoded_total: oversized.len() as u64,
                object_sha256: Sha256::digest(&oversized).to_vec(),
                payload: oversized,
                final_chunk: true,
            }])
            .unwrap_err(),
        WorkerConnectionError::ProtocolFailure
    );
    connection.poll_transport().unwrap();

    let mut complete_stream = connection.fetch_transport_probe().unwrap();
    let mut complete_chunks = 0_u32;
    let mut complete_bytes = 0_u64;
    while let Some(chunk) = complete_stream.next_chunk().unwrap() {
        complete_chunks += 1;
        complete_bytes += chunk.payload.len() as u64;
    }
    assert_eq!(complete_chunks, 256);
    assert_eq!(complete_bytes, 256 * 128 * 1024);

    let mut stream = connection.fetch_transport_probe().unwrap();
    let first = stream.next_chunk().unwrap().unwrap();
    assert_eq!(first.ordinal, 0);
    assert_eq!(first.payload.len(), 128 * 1024);
    assert_eq!(
        first.object_sha256,
        [
            0xed, 0xea, 0xde, 0xc8, 0xf6, 0x38, 0x05, 0x56, 0x89, 0xd5, 0xbe, 0x63, 0xb4, 0xbc,
            0xf2, 0x65, 0x4f, 0xb6, 0x4b, 0xf9, 0x1f, 0xb6, 0x65, 0x1e, 0x9a, 0x92, 0x4f, 0x05,
            0x2a, 0x9c, 0x7d, 0xb0,
        ]
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    let stalled = loop {
        let before = connection.transport_probe_status().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let after = connection.transport_probe_status().unwrap();
        if before.phase == "waiting"
            && after.phase == "waiting"
            && before.completed == after.completed
            && after.completed > 0
            && after.completed < 256
        {
            break after;
        }
        assert!(
            Instant::now() < deadline,
            "bulk producer never backpressured"
        );
    };
    let control_started = Instant::now();
    connection.poll_transport().unwrap();
    assert_eq!(
        connection.cancel_transport_probe().unwrap(),
        AckDisposition::NotFound
    );
    assert_eq!(
        connection.revoke_transport_probe().unwrap(),
        AckDisposition::Installed
    );
    assert!(control_started.elapsed() < Duration::from_secs(1));
    assert_eq!(
        connection.transport_probe_status().unwrap().completed,
        stalled.completed
    );

    drop(stream);
    let deadline = Instant::now() + Duration::from_secs(3);
    while connection.transport_probe_status().unwrap().phase != "released" {
        assert!(
            Instant::now() < deadline,
            "dropping bulk stream did not release producer"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
    assert!(!connection.is_live());
    for _ in 0..3 {
        assert_eq!(
            connection.poll_transport().unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
}

#[test]
fn unexpected_child_loss_never_reconnects_either_grpc_lane() {
    let (_root, mut started) = started_sidecar("worker-exit-after-ready");
    let connection = started.worker_connections().pop().unwrap().1;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        started.function_runtime_status("parquet.recognize"),
        FunctionRuntimeStatus::WorkerEpochFailed
    );
    for _ in 0..3 {
        assert_eq!(
            connection.poll_transport().unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    assert!(started.shutdown().is_err());
}

#[test]
fn abort_closes_both_lanes_while_a_bulk_stream_is_still_owned() {
    let (_root, started) = started_sidecar("worker-good");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    let mut stream = connection.fetch_transport_probe().unwrap();
    assert!(stream.next_chunk().unwrap().is_some());

    connection.abort();
    assert!(!connection.is_live());
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match stream.next_chunk() {
            Err(_) | Ok(None) => break,
            Ok(Some(_)) => {}
        }
        assert!(
            Instant::now() < deadline,
            "bulk lane remained readable after host abort"
        );
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    started.shutdown().unwrap();
}

fn started_sidecar(executable_name: &str) -> (tempfile::TempDir, StartedInventory) {
    let root = tempfile::tempdir().unwrap();
    let worker_path = format!("{PACKAGE_DIRECTORY}/{executable_name}");
    std::fs::create_dir_all(root.path().join(PACKAGE_DIRECTORY)).unwrap();
    std::fs::copy(
        env!("CARGO_BIN_EXE_prisena-format-plugin-test-sidecar"),
        root.path().join(&worker_path),
    )
    .unwrap();
    std::fs::set_permissions(
        root.path().join(&worker_path),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();

    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let operation_catalog = lifecycle_test_operation_catalog_v1(&platform);
    let operation_catalog_bytes = serde_json::to_vec_pretty(&operation_catalog).unwrap();
    std::fs::write(
        root.path().join(OPERATION_CATALOG_PATH),
        &operation_catalog_bytes,
    )
    .unwrap();
    let worker = artifact(
        "worker.main",
        ArtifactFileRole::Worker,
        &worker_path,
        0o700,
        &std::fs::read(root.path().join(&worker_path)).unwrap(),
    );
    let operation_catalog_artifact = artifact(
        OPERATION_CATALOG_ARTIFACT_ID_V1,
        ArtifactFileRole::PrivateSchema,
        OPERATION_CATALOG_PATH,
        0o644,
        &operation_catalog_bytes,
    );
    let host_catalog = HostCatalog::managed(Vec::new()).unwrap();
    let format = host_catalog.format("parquet").unwrap();
    let function = host_catalog.function("parquet.recognize").unwrap();
    let manifest = FormatPackageManifestV1 {
        schema_version: PACKAGE_SCHEMA_V1.into(),
        package_id: "prisena.lifecycle.test.v1".into(),
        startup_contract: managed_startup_contract_identity_v1(&platform),
        platform: platform.clone(),
        provider: FormatProviderV1::WorkerGroup {
            worker_group_id: "test.parquet.worker".into(),
            build_groups: vec![CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            }],
            compiled_private_roles: function.uses.clone(),
            executable_path: worker_path,
        },
        artifact_files: vec![worker.clone(), operation_catalog_artifact.clone()],
        formats: vec![FormatContributionV1 {
            format_id: "parquet".into(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
            provided_functions: vec!["parquet.recognize".into()],
            source_modes: vec![SourceMode::LocalFd],
            recognizers: vec![RecognizerDeclarationV1 {
                candidate_kind: RecognitionCandidateKind::File,
                all: vec![RecognitionRuleV1::Extension {
                    extension: ".parquet".into(),
                }],
            }],
        }],
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    std::fs::write(root.path().join(MANIFEST_PATH), &manifest_bytes).unwrap();
    let inventory = PluginInventoryV1 {
        schema_version: INVENTORY_SCHEMA_V1.into(),
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: host_catalog.sha256().clone(),
        packages: vec![SelectedPackageV1 {
            manifest_path: MANIFEST_PATH.into(),
            expected_artifact: ArtifactIdentity {
                manifest_sha256: digest(&manifest_bytes),
                content_sha256: artifact_content_identity(&[worker, operation_catalog_artifact]),
            },
            selected_functions: vec!["parquet.recognize".into()],
        }],
    };
    std::fs::write(
        root.path().join("inventory.json"),
        serde_json::to_vec_pretty(&inventory).unwrap(),
    )
    .unwrap();
    let provider = ExplicitInventoryProvider::new(
        root.path().to_path_buf(),
        "inventory.json".into(),
        managed_startup_contract_identity_v1(&platform),
        host_catalog.sha256().clone(),
        platform,
    );
    let StartupOutcome::Ready(started) = start_inventory_with_operations(&provider, &host_catalog)
    else {
        panic!("the lifecycle sidecar did not reach operation-ready")
    };
    (root, started)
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
            ArtifactFileRole::Helper => "helper",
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
