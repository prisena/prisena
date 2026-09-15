use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, OPERATION_CATALOG_ARTIFACT_ID_V1, PACKAGE_SCHEMA_V1, PlatformIdentity,
    PluginInventoryV1, RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1,
    SelectedPackageV1, Sha256Digest, SourceMode, lifecycle_test_operation_catalog_v1,
    managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, HostCatalog, HostGrant, HostOperationRequest, StartupOutcome,
    start_inventory_with_operations,
};
use sha2::{Digest, Sha256};

const PACKAGE_DIRECTORY: &str = "packages/lifecycle-test";
const MANIFEST_PATH: &str = "packages/lifecycle-test/manifest.json";
const WORKER_PATH: &str = "packages/lifecycle-test/worker-good";
const OPERATION_CATALOG_PATH: &str = "packages/lifecycle-test/operation-catalog.json";

#[test]
fn supervised_sidecar_attaches_operation_lanes_and_releases_its_subjects() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join(PACKAGE_DIRECTORY)).unwrap();
    std::fs::copy(
        env!("CARGO_BIN_EXE_prisena-format-plugin-test-sidecar"),
        root.path().join(WORKER_PATH),
    )
    .unwrap();
    std::fs::set_permissions(
        root.path().join(WORKER_PATH),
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
        WORKER_PATH,
        0o700,
        &std::fs::read(root.path().join(WORKER_PATH)).unwrap(),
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
            executable_path: WORKER_PATH.into(),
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
    let connections = started.worker_connections();
    assert_eq!(connections.len(), 1);
    let connection = &connections[0].1;

    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"supervised-source").unwrap();
    let opened = connection
        .call(HostOperationRequest {
            operation_key: "lifecycle.open".into(),
            owner: prisena_format_plugin_contract::OperationOwnerV1::Opening {
                window_id: "window-sidecar".into(),
                open_request_id: "open-sidecar".into(),
            },
            private_request: request("open"),
            budget: budget(),
            grants: vec![HostGrant::LocalFileRead(File::open(source.path()).unwrap())],
            deadline: Duration::from_secs(2),
        })
        .unwrap();
    let audit = opened.candidate.as_ref().unwrap();
    connection
        .commit_candidate(
            opened.operation_id,
            audit,
            "claim-sidecar",
            "session-sidecar",
        )
        .unwrap();
    let projected = connection
        .call(HostOperationRequest {
            operation_key: "lifecycle.project".into(),
            owner: prisena_format_plugin_contract::OperationOwnerV1::Session {
                window_id: "window-sidecar".into(),
                session_id: "session-sidecar".into(),
            },
            private_request: request("project"),
            budget: budget(),
            grants: Vec::new(),
            deadline: Duration::from_secs(2),
        })
        .unwrap();
    assert_eq!(projected.private_response, b"supervised-source");
    started.shutdown().unwrap();
    assert!(!connection.is_live());
}

fn request(value: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "mode": "normal",
        "delayMillis": 0,
        "value": value,
    }))
    .unwrap()
}

fn budget() -> prisena_format_plugin_contract::OperationBudgetV1 {
    prisena_format_plugin_contract::OperationBudgetV1 {
        source_bytes: "1048576".into(),
        working_bytes: "1048576".into(),
        retained_bytes: "1048576".into(),
        output_bytes: "1048576".into(),
        host_requests: 32,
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
