#![cfg(feature = "format-hudi")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, ConnectionDefaultRegion, CredentialAvailability, CredentialKind,
    CredentialMaterial, CustomEndpoint, DelegatedOutputAuthority, GenerationOutputDisposition,
    JobState, LocalSourceAuthority, LocalSourceForm, OwnerKind, OwnerReference, RemoteAddressing,
    RemoteEndpoint, RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority,
    RemoteTransportSecurity, SourceAuthority, SupplyCredentialsRequest, remote_endpoint,
    remote_region_binding, source_authority,
};
use prisena_format_plugin_contract::{
    ArtifactIdentity, OperationCatalogV1, PlatformIdentity, QueryRunEnvelopeV1, Sha256Digest,
    WorkerJobSettingsV1, WorkerOpenReadPolicyV1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostJobRequest, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, HudiRuntime, WriterProgress, generate_hudi,
};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-hudi-test-1";
const COW_FIXTURE: &str = "v6_nonpartitioned";
const MOR_FIXTURE: &str = "table_log_compaction";
const V8_FIXTURE: &str = "v8_nonpartitioned";
const PROPERTIES_RELATIVE: &str = ".hoodie/hoodie.properties";

#[test]
fn public_worker_publishes_the_exact_hudi_catalog_and_local_bound_instant() {
    let worker = ConnectedWorker::start();
    let operations = worker
        .catalog
        .operations
        .iter()
        .filter(|operation| operation.operation_key.starts_with("hudi."))
        .collect::<Vec<_>>();
    assert_eq!(operations.len(), 14);
    assert_eq!(
        operations
            .iter()
            .map(|operation| operation.function_id.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        14
    );

    let (_fixture, table) = materialize_fixture(COW_FIXTURE);
    let source = local_table_source("source-hudi-local", &table);
    let (session_id, opened) = open_local_session(
        &worker.connection,
        "window-local",
        "open-local",
        source.clone(),
    );
    assert_eq!(opened["schemaVersion"], "prisena-hudi-open-result-v1");
    assert_eq!(
        opened["currentRevision"]["boundInstant"]["action"],
        "commit"
    );
    assert_eq!(
        opened["currentRevision"]["boundInstant"]["tableVersion"],
        "6"
    );
    assert_eq!(
        opened["overview"]["format"]["tableContract"]["tableType"],
        "COPY_ON_WRITE"
    );
    assert_eq!(opened["query"]["status"], "available");
    assert_eq!(opened["query"]["exactInstant"], true);
    assert_eq!(opened["query"]["morExecution"], false);
    assert!(
        opened["overview"]["sourceRevision"]
            .as_str()
            .unwrap()
            .starts_with("hudi·")
    );
    assert!(opened["childStructure"]["parquet"].as_u64().unwrap() >= 1);
    assert_eq!(opened["childStructure"]["complete"], true);
    let retained = &opened["retainedAccount"]["hudiRetained"];
    assert!(retained["activeBaseFiles"].as_u64().unwrap() >= 1);
    assert!(retained["timelineOccurrences"].as_u64().unwrap() >= 1);
    assert_eq!(retained["closureMembers"], 0);

    let instant = project(
        &worker.connection,
        "hudi.instant.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(instant["overview"], opened["overview"]);
    assert_eq!(
        instant["boundInstant"],
        opened["currentRevision"]["boundInstant"]
    );
    assert_eq!(instant["tableContract"]["tableType"], "COPY_ON_WRITE");
    assert_eq!(
        instant["retainedAccount"]["measurement"],
        "hudiBoundInstantAndNativeChildrenV1"
    );
    assert!(instant["sections"].as_array().unwrap().len() >= 9);

    let occurrences = project(
        &worker.connection,
        "hudi.timeline.v1",
        &session_id,
        serde_json::json!({"view": "occurrences", "offset": 0, "limit": 100}),
    );
    assert_eq!(occurrences["kind"], "timelineOccurrences");
    assert!(decimal(&occurrences["total"]) >= 1);
    assert_eq!(occurrences["items"][0]["kind"], "timelineOccurrence");
    let metadata = project(
        &worker.connection,
        "hudi.timeline.v1",
        &session_id,
        serde_json::json!({"view": "instantMetadata", "offset": 0, "limit": 100}),
    );
    assert_eq!(metadata["kind"], "instantMetadata");
    let slices = project(
        &worker.connection,
        "hudi.layout.v1",
        &session_id,
        serde_json::json!({"view": "fileSlices", "offset": 0, "limit": 100}),
    );
    assert_eq!(slices["kind"], "fileSlices");
    assert!(decimal(&slices["total"]) >= 1);
    let partitions = project(
        &worker.connection,
        "hudi.layout.v1",
        &session_id,
        serde_json::json!({"view": "partitions", "offset": 0, "limit": 100}),
    );
    assert_eq!(partitions["kind"], "partitions");
    let artifacts = project(
        &worker.connection,
        "hudi.artifacts.v1",
        &session_id,
        serde_json::json!({"view": "artifacts", "offset": 0, "limit": 100}),
    );
    assert_eq!(artifacts["kind"], "artifacts");
    assert!(decimal(&artifacts["total"]) >= 1);
    let base_files = active_base_files(&worker.connection, &session_id);
    let file_reference = base_files["items"][0]["fileRef"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(base_files["items"][0]["format"], "parquet");

    let raw_page = project(
        &worker.connection,
        "hudi.raw-values.v1",
        &session_id,
        serde_json::json!({"view": "page", "offset": 0, "limit": 1}),
    );
    assert_eq!(raw_page["kind"], "rawValues");
    let value_reference = raw_page["items"][0]["valueRef"]
        .as_str()
        .unwrap()
        .to_owned();
    let raw = project(
        &worker.connection,
        "hudi.raw-values.v1",
        &session_id,
        serde_json::json!({
            "view": "window",
            "valueReference": value_reference,
            "offset": 0,
            "length": 64
        }),
    );
    assert!(!raw["utf8"].as_str().unwrap().is_empty());
    let inventory = project(
        &worker.connection,
        "hudi.provider-inventory.v1",
        &session_id,
        page_request(),
    );
    assert!(inventory["total"].as_u64().unwrap() >= 2);
    assert!(
        inventory["closureSha256"]
            .as_str()
            .is_some_and(|value| value.len() == 64)
    );

    let child_schema = project(
        &worker.connection,
        "hudi.child.parquet.structure.v1",
        &session_id,
        serde_json::json!({
            "fileReference": file_reference,
            "view": {"kind": "schema"}
        }),
    );
    assert!(!child_schema["fields"].as_array().unwrap().is_empty());
    let row_groups = project(
        &worker.connection,
        "hudi.child.parquet.structure.v1",
        &session_id,
        serde_json::json!({
            "fileReference": file_reference,
            "view": {"kind": "rowGroups", "offset": 0, "limit": 10}
        }),
    );
    assert!(row_groups["total"].as_u64().unwrap() >= 1);
    let preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "hudi.child.parquet.preview.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({
                "fileReference": file_reference,
                "scope": {"kind": "file"},
                "offset": 0,
                "limit": 2
            }),
            default_policy(),
        ),
    );
    assert_eq!(preview["rows"].as_array().unwrap().len(), 2);
    assert_eq!(preview["semantics"], "physicalFileRows");

    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "hudi.query.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({
                "sql": "SELECT id, name FROM data WHERE id IN (1, 4) ORDER BY id"
            }),
            default_policy(),
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 2);
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "1");
    assert_eq!(query.private["output"]["execution"]["rows"][1][0], "4");
    assert_eq!(query.private["providerAudit"]["complete"], true);
    assert_eq!(query.private["providerAudit"]["mutationAttempts"], "0");

    assert_eq!(
        worker
            .connection
            .release_session(
                owner(OwnerKind::Session, "window-local", &session_id),
                session_id.clone(),
            )
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        worker
            .connection
            .project_retained("hudi.instant.v1", session_id, br#"{}"#.to_vec())
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
fn public_worker_retains_merge_on_read_log_evidence_and_types_unsupported_query() {
    let worker = ConnectedWorker::start();
    let (_fixture, table) = materialize_fixture(MOR_FIXTURE);
    let source = local_table_source("source-hudi-mor", &table);
    let (session_id, opened) =
        open_local_session(&worker.connection, "window-mor", "open-mor", source.clone());
    assert_eq!(
        opened["overview"]["format"]["tableContract"]["tableType"],
        "MERGE_ON_READ"
    );
    assert_eq!(opened["query"]["status"], "available");
    assert_eq!(opened["query"]["morExecution"], true);
    let log_blocks = project(
        &worker.connection,
        "hudi.artifacts.v1",
        &session_id,
        serde_json::json!({"view": "logBlocks", "offset": 0, "limit": 100}),
    );
    assert_eq!(log_blocks["kind"], "logBlocks");
    assert!(decimal(&log_blocks["total"]) >= 1);
    assert!(
        opened["retainedAccount"]["hudiRetained"]["logBlocks"]
            .as_u64()
            .unwrap()
            >= 1
    );
    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "hudi.query.v1",
            "window-mor",
            &session_id,
            &source,
            serde_json::json!({
                "sql": "SELECT key, level, severity, round FROM data ORDER BY key"
            }),
            default_policy(),
        ),
    );
    assert_eq!(
        query.private["output"]["execution"]["rows"],
        serde_json::json!([
            ["k1", "U1", "1", "2"],
            ["k2", "U2", "2", "3"],
            ["k3", "ERROR", "99", "4"]
        ])
    );

    let (_unsupported_fixture, unsupported_table) = materialize_fixture(V8_FIXTURE);
    let properties = unsupported_table.join(PROPERTIES_RELATIVE);
    let text = fs::read_to_string(&properties).unwrap();
    fs::write(
        &properties,
        text.replace(
            "hoodie.table.type=COPY_ON_WRITE",
            "hoodie.table.type=MERGE_ON_READ",
        ),
    )
    .unwrap();
    let unsupported_source = local_table_source("source-hudi-v8-mor", &unsupported_table);
    let (unsupported_session, unsupported) = open_local_session(
        &worker.connection,
        "window-mor",
        "open-v8-mor",
        unsupported_source.clone(),
    );
    assert_eq!(
        unsupported["overview"]["format"]["tableContract"]["tableVersion"],
        "8"
    );
    assert_eq!(unsupported["query"]["status"], "disabled");
    assert_eq!(unsupported["query"]["code"], "hudiV8MorQueryUnsupported");
    let failed = submit_session_job(
        &worker.connection,
        "hudi.query.v1",
        "window-mor",
        &unsupported_session,
        &unsupported_source,
        serde_json::json!({"sql": "SELECT * FROM data"}),
        default_policy(),
    );
    assert_eq!(JobState::try_from(failed.state).unwrap(), JobState::Failed);
    let failure = failed.failure.unwrap();
    assert_eq!(failure.code.as_deref(), Some("queryUnavailable"));
    assert_eq!(
        failure.subject.as_deref(),
        Some("hudiV8MorQueryUnsupported")
    );
    worker.stop();
}

#[test]
fn public_worker_freezes_remote_closure_and_revalidates_fresh_credentials() {
    let worker = ConnectedWorker::start();
    let (_fixture, table) = materialize_fixture(COW_FIXTURE);
    let remote = RemoteTableFixture::new(&table, "lake/v6_nonpartitioned");
    let connection_revision = "connection-revision-hudi";
    let source = remote_table_source("source-remote-hudi", connection_revision, &remote);
    let (session_id, opened) = open_remote_session(
        &worker.connection,
        "window-remote",
        "open-remote",
        source.clone(),
        connection_revision,
        "credential-open",
    );
    assert_eq!(
        opened["currentRevision"]["boundInstant"]["action"],
        "commit"
    );
    assert!(opened["childStructure"]["parquet"].as_u64().unwrap() >= 1);
    assert!(
        opened["overview"]["sourcePath"]
            .as_str()
            .unwrap()
            .starts_with("s3://bucket/lake/v6_nonpartitioned")
    );
    let retained = &opened["retainedAccount"]["hudiRetained"];
    assert!(retained["positiveObjectRevisions"].as_u64().unwrap() >= 4);
    assert!(retained["negativeObservations"].as_u64().unwrap() >= 1);
    assert_eq!(
        retained["closureMembers"].as_u64().unwrap(),
        retained["positiveObjectRevisions"].as_u64().unwrap()
            + retained["negativeObservations"].as_u64().unwrap()
    );
    assert!(retained["remoteClosureRetainedBytes"].as_u64().unwrap() > 0);
    let base_files = active_base_files(&worker.connection, &session_id);
    let file_reference = base_files["items"][0]["fileRef"]
        .as_str()
        .unwrap()
        .to_owned();
    let preview = claim_json(
        &worker.connection,
        submit_remote_session_job(
            &worker.connection,
            "hudi.child.parquet.preview.v1",
            "window-remote",
            &session_id,
            &source,
            connection_revision,
            serde_json::json!({
                "fileReference": file_reference,
                "scope": {"kind": "file"},
                "offset": 0,
                "limit": 2
            }),
            default_policy(),
            "credential-preview",
        ),
    );
    assert_eq!(preview["rows"].as_array().unwrap().len(), 2);

    let query = claim_query(
        &worker.connection,
        submit_remote_session_job(
            &worker.connection,
            "hudi.query.v1",
            "window-remote",
            &session_id,
            &source,
            connection_revision,
            serde_json::json!({
                "sql": "SELECT id, name FROM data WHERE id IN (1, 4) ORDER BY id"
            }),
            default_policy(),
            "credential-query",
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 2);
    assert_eq!(query.private["output"]["execution"]["rows"][1][0], "4");

    let latest_source =
        remote_table_source("source-remote-hudi-latest", connection_revision, &remote);
    let (latest_session, latest_opened) = open_remote_session(
        &worker.connection,
        "window-remote",
        "open-remote-latest",
        latest_source.clone(),
        connection_revision,
        "credential-open-latest",
    );
    assert_eq!(latest_opened["currentRevision"], opened["currentRevision"]);

    remote.replace(
        PROPERTIES_RELATIVE,
        b"hoodie.table.name=changed\nhoodie.table.type=COPY_ON_WRITE\n".to_vec(),
    );
    let failed = submit_remote_session_job(
        &worker.connection,
        "hudi.query.v1",
        "window-remote",
        &session_id,
        &source,
        connection_revision,
        serde_json::json!({"sql": "SELECT COUNT(*) FROM data"}),
        default_policy(),
        "credential-query-after-change",
    );
    assert_eq!(JobState::try_from(failed.state).unwrap(), JobState::Failed);
    assert_eq!(
        failed.failure.and_then(|failure| failure.code),
        Some("sourceChanged".into())
    );
    let projected = project(
        &worker.connection,
        "hudi.instant.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(
        projected["boundInstant"],
        opened["currentRevision"]["boundInstant"]
    );

    assert_eq!(
        worker
            .connection
            .revoke_connection_revision(connection_revision.into(), "revoke-hudi-1".into(),)
            .unwrap(),
        AckDisposition::Installed
    );
    let revoked = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "hudi.query.v1".into(),
                owner: owner(OwnerKind::Session, "window-remote", &latest_session),
                session_id: Some(latest_session),
                private_request: serde_json::to_vec(
                    &serde_json::json!({"sql": "SELECT COUNT(*) FROM data"}),
                )
                .unwrap(),
                source_reference: latest_source.source_reference.clone(),
                connection_revision: Some(connection_revision.into()),
                source_authority: None,
                output_authority: None,
            },
            default_policy(),
        )
        .unwrap();
    assert_eq!(
        worker.connection.submit_prepared(&revoked).unwrap_err(),
        WorkerConnectionError::PermissionDenied
    );
    worker.stop();
}

#[test]
fn public_worker_owns_the_exact_jvm_helper_and_drains_cancel_failure_and_tamper() {
    let resources = FakeHudiResources::new();
    fs::write(resources.root.path().join("unexpected"), b"extra").unwrap();
    assert_eq!(
        HudiRuntime::admit_resource_root(resources.root.path())
            .unwrap_err()
            .code,
        "runtimeIdentityMismatch"
    );
    fs::remove_file(resources.root.path().join("unexpected")).unwrap();
    let helper = HudiRuntime::admit_resource_root(resources.root.path()).unwrap();
    assert_eq!(helper.protocol_version(), 2);
    assert_eq!(helper.java_version(), "17.0.20.1+1");
    assert!(helper.is_available());
    let direct_output = tempfile::tempdir().unwrap();
    let direct_spec: GenerationSpec = serde_json::from_value(serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region", "nation"],
        "formats": ["hudi"]
    }))
    .unwrap();
    let direct = generate_hudi(&direct_spec, direct_output.path(), &helper, &NoopObserver).unwrap();
    assert_eq!(direct.len(), 2);
    assert_eq!(direct[0].row_count, 5);
    assert_eq!(direct[1].row_count, 25);
    assert_eq!(
        fs::read_to_string(&resources.marker)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["region", "nation"]
    );
    fs::remove_file(&resources.marker).unwrap();
    let worker = ConnectedWorker::start_with_helper(helper);

    let (_fixture, table) = materialize_fixture(COW_FIXTURE);
    let inspect_source = local_table_source("source-no-helper", &table);
    let (inspect_session, _) = open_local_session(
        &worker.connection,
        "window-helper",
        "open-no-helper",
        inspect_source.clone(),
    );
    let inspected = submit_session_job(
        &worker.connection,
        "hudi.query.v1",
        "window-helper",
        &inspect_session,
        &inspect_source,
        serde_json::json!({"sql": "SELECT COUNT(*) FROM data"}),
        default_policy(),
    );
    assert_succeeded(&inspected);
    claim_json(&worker.connection, inspected);
    assert!(
        !resources.marker.exists(),
        "inspect/query launched the helper"
    );

    let output_parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-hudi-success";
    let options = serde_json::json!({
        "indexType": "bloom",
        "compression": "snappy",
        "rowGroupMiB": 4,
        "pageKiB": 256,
        "maxFileMiB": 32
    });
    let generated = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["hudi"],
                "formatOptions": {"hudi": options}
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                generation_id,
                "tpch-hudi",
                "window-helper",
            )),
        },
        default_policy(),
    );
    assert_succeeded(&generated);
    assert_eq!(
        GenerationOutputDisposition::try_from(generated.generation_output_disposition).unwrap(),
        GenerationOutputDisposition::Published
    );
    let generated_reference = generated.result.unwrap();
    let generated_result = worker
        .connection
        .fetch_result(generated_reference.clone())
        .unwrap();
    let envelope = generated_result.generation_result.as_ref().unwrap();
    assert_eq!(envelope.outputs.len(), 1);
    assert_eq!(envelope.outputs[0].format, "hudi");
    assert_eq!(envelope.outputs[0].row_count, 5);
    assert_eq!(envelope.outputs[0].relative_open_path, "hudi/region");
    let private: serde_json::Value =
        serde_json::from_slice(&generated_result.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-hudi-generation-result-v1"
    );
    assert_eq!(private["container"], "hudiTable");
    assert_eq!(private["readback"], "boundCopyOnWriteInstant");
    assert_eq!(private["formatOptions"], options);
    assert_eq!(private["helper"]["protocolVersion"], 2);
    assert_eq!(private["helper"]["javaVersion"], "17.0.20.1+1");
    assert_eq!(private["helper"]["inputFingerprint"], "a".repeat(64));
    assert_eq!(private["outputs"][0]["activeBaseFiles"], 1);
    assert_eq!(private["outputs"][0]["declaredRows"], 5);
    worker
        .connection
        .acknowledge_result(generated_reference)
        .unwrap();
    assert_eq!(
        fs::read_to_string(&resources.marker)
            .unwrap()
            .lines()
            .count(),
        1
    );
    let published = output_parent.path().join("tpch-hudi/hudi/region");
    assert!(published.join(PROPERTIES_RELATIVE).is_file());

    let published_source = local_table_source("source-published-hudi", &published);
    let (published_session, published_opened) = open_local_session(
        &worker.connection,
        "window-helper",
        "open-published-hudi",
        published_source.clone(),
    );
    assert_eq!(
        published_opened["overview"]["format"]["tableContract"]["tableType"],
        "COPY_ON_WRITE"
    );
    let readback = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "hudi.query.v1",
            "window-helper",
            &published_session,
            &published_source,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
        ),
    );
    assert_eq!(readback.private["output"]["execution"]["rows"][0][0], "5");

    let failed_id = "generation-hudi-failure";
    let failed = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", failed_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["supplier"],
                "formats": ["hudi"]
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                failed_id,
                "tpch-failed",
                "window-helper",
            )),
        },
        default_policy(),
    );
    assert_failed_with(&failed, "writeFailed");
    assert!(!output_parent.path().join("tpch-failed").exists());

    let cancel_id = "generation-hudi-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "hudi.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-helper", cancel_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["hudi"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    output_parent.path(),
                    cancel_id,
                    "tpch-canceled",
                    "window-helper",
                )),
            },
            default_policy(),
        )
        .unwrap();
    let job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_to_string(&resources.marker).map_or(0, |value| value.lines().count()) < 3
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        worker
            .connection
            .cancel_job(None, Some(job.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    let canceled = worker.connection.wait_for_terminal(&job).unwrap();
    assert_eq!(
        JobState::try_from(canceled.state).unwrap(),
        JobState::Canceled
    );
    assert!(!output_parent.path().join("tpch-canceled").exists());

    fs::OpenOptions::new()
        .append(true)
        .open(resources.jar())
        .unwrap()
        .write_all(b"\n# changed\n")
        .unwrap();
    let tampered_id = "generation-hudi-tampered";
    let tampered = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", tampered_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["hudi"]
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                tampered_id,
                "tpch-tampered",
                "window-helper",
            )),
        },
        default_policy(),
    );
    assert_failed_with(&tampered, "runtimeIdentityMismatch");
    assert!(!output_parent.path().join("tpch-tampered").exists());
    worker.stop();
}

#[test]
fn public_worker_without_a_helper_types_generation_and_surfaces_worker_loss() {
    let mut worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-hudi-no-helper";
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["hudi"]
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                parent.path(),
                generation_id,
                "tpch-hudi-no-helper",
                "window-generation",
            )),
        },
        default_policy(),
    );
    assert_failed_with(&terminal, "runtimeUnavailable");
    assert!(!parent.path().join("tpch-hudi-no-helper").exists());

    let (_fixture, table) = materialize_fixture(COW_FIXTURE);
    let source = local_table_source("source-hudi-loss", &table);
    let (session_id, _) =
        open_local_session(&worker.connection, "window-generation", "open-loss", source);
    worker.kill();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.connection.is_live() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    assert_eq!(
        worker
            .connection
            .project_retained("hudi.instant.v1", session_id, br#"{}"#.to_vec())
            .unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    worker.stop();
}

#[test]
#[ignore = "requires the prepared generator runtime under src-tauri/resources"]
fn bundled_jvm_helper_generates_a_table_the_worker_reopens_and_queries() {
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/generator-runtime");
    let helper = HudiRuntime::admit_resource_root(&resources).unwrap();
    let worker = ConnectedWorker::start_with_helper(helper);
    let output_parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-hudi-bundled";
    let generated = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-bundled", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region", "nation"],
                "formats": ["hudi"]
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                generation_id,
                "tpch-hudi-bundled",
                "window-bundled",
            )),
        },
        default_policy(),
    );
    assert_succeeded(&generated);
    let reference = generated.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let envelope = result.generation_result.unwrap();
    assert_eq!(envelope.outputs.len(), 2);
    assert_eq!(envelope.outputs[1].row_count, 25);
    worker.connection.acknowledge_result(reference).unwrap();

    let nation = output_parent.path().join("tpch-hudi-bundled/hudi/nation");
    let source = local_table_source("source-bundled-nation", &nation);
    let (session_id, _) = open_local_session(
        &worker.connection,
        "window-bundled",
        "open-bundled-nation",
        source.clone(),
    );
    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "hudi.query.v1",
            "window-bundled",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
        ),
    );
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "25");
    worker.stop();
}

#[test]
#[ignore = "requires the pinned Silo controller environment"]
fn silo_default_worker_hudi_round_trip() {
    let worker = ConnectedWorker::start();
    let revision = "revision-silo-hudi";
    let source = silo_source("source-silo-hudi", revision);
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo-hudi"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-hudi-open",
        silo_credentials(),
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let opened: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(
        opened["currentRevision"]["boundInstant"]["action"],
        "commit"
    );
    assert!(opened["childStructure"]["parquet"].as_u64().unwrap() >= 1);
    assert!(
        opened["retainedAccount"]["hudiRetained"]["positiveObjectRevisions"]
            .as_u64()
            .unwrap()
            >= 4
    );
    worker.connection.acknowledge_result(reference).unwrap();

    let query = claim_query(
        &worker.connection,
        submit_with_credentials(
            &worker.connection,
            HostJobRequest {
                operation_key: "hudi.query.v1".into(),
                owner: owner(OwnerKind::Session, "window-silo", &session_id),
                session_id: Some(session_id.clone()),
                private_request: serde_json::to_vec(&serde_json::json!({
                    "sql": "SELECT id, name FROM data WHERE id IN (1, 4) ORDER BY id"
                }))
                .unwrap(),
                source_reference: source.source_reference.clone(),
                connection_revision: Some(revision.into()),
                source_authority: None,
                output_authority: None,
            },
            default_policy(),
            "credential-silo-hudi-query",
            silo_credentials(),
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 2);
    assert!(decimal(&active_base_files(&worker.connection, &session_id)["total"]) >= 1);
    worker.stop();
}

#[test]
#[ignore = "requires the pinned Silo controller environment with its endpoint stopped"]
fn silo_default_worker_hudi_endpoint_unavailable_is_typed() {
    let worker = ConnectedWorker::start();
    let source = silo_source("source-silo-hudi-stopped", "revision-silo-hudi-stopped");
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "hudi.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo-hudi-stopped"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-hudi-stopped",
        silo_credentials(),
    );
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        terminal
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceReadFailed")
    );
    worker.stop();
}

struct ConnectedWorker {
    connection: WorkerConnection,
    catalog: OperationCatalogV1,
    abort: UnixStream,
    thread: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
}

impl ConnectedWorker {
    fn start() -> Self {
        Self::start_inner(None)
    }

    fn start_with_helper(helper: HudiRuntime) -> Self {
        Self::start_inner(Some(helper))
    }

    fn start_inner(helper: Option<HudiRuntime>) -> Self {
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let abort = worker_control.try_clone().unwrap();
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        #[cfg(not(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-iceberg",
            feature = "format-delta"
        )))]
        let (catalog, adapter) = if let Some(helper) = helper {
            prisena_default_worker::hudi_adapter_runtime_with_helper_for_tests(&platform, helper)
                .unwrap()
        } else {
            prisena_default_worker::hudi_adapter_runtime_for_tests(&platform).unwrap()
        };
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-iceberg",
            feature = "format-delta"
        ))]
        let (catalog, adapter) = if let Some(helper) = helper {
            prisena_default_worker::parquet_csv_avro_orc_paimon_iceberg_delta_hudi_adapter_runtime_with_helper_for_tests(
                &platform, helper,
            )
            .unwrap()
        } else {
            prisena_default_worker::parquet_csv_avro_orc_paimon_iceberg_delta_hudi_adapter_runtime_for_tests(
                &platform,
            )
            .unwrap()
        };
        let artifact = ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        };
        let selected_function_ids = catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect::<BTreeSet<_>>();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                artifact: artifact.clone(),
                worker_group_id: WORKER_GROUP.into(),
                launch_nonce: "c".repeat(64),
                process_epoch: PROCESS_EPOCH.into(),
                connection_epoch: 1,
                submit_reply_delay: None,
                cancel_reply_delay: None,
                revoke_reply_delay: None,
                revoke_reply_nonce_override: None,
            },
            JobRuntimePolicy::default(),
            adapter,
        )
        .unwrap();
        let thread = std::thread::spawn(move || runtime.run());
        let connection = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                operation_contract: catalog.operation_contract.clone(),
                operation_catalog: catalog.clone(),
                artifact,
                launch_nonce: "c".repeat(64),
                process_epoch: PROCESS_EPOCH.into(),
                connection_epoch: 1,
                selected_function_ids,
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        Self {
            connection,
            catalog,
            abort,
            thread: Some(thread),
        }
    }

    fn kill(&mut self) {
        let _ = self.abort.shutdown(std::net::Shutdown::Both);
    }

    fn stop(mut self) {
        self.kill();
        drop(self.connection);
        self.thread.take().unwrap().join().unwrap().unwrap();
    }
}

fn submit(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    connection.wait_for_terminal(&job).unwrap()
}

fn submit_session_job(
    connection: &WorkerConnection,
    operation_key: &str,
    window_id: &str,
    session_id: &str,
    source: &SourceAuthority,
    private_request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    submit(
        connection,
        HostJobRequest {
            operation_key: operation_key.into(),
            owner: owner(OwnerKind::Session, window_id, session_id),
            session_id: Some(session_id.into()),
            private_request: serde_json::to_vec(&private_request).unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        },
        policy,
    )
}

#[allow(clippy::too_many_arguments)]
fn submit_remote_session_job(
    connection: &WorkerConnection,
    operation_key: &str,
    window_id: &str,
    session_id: &str,
    source: &SourceAuthority,
    connection_revision: &str,
    private_request: serde_json::Value,
    policy: FrozenHostJobPolicy,
    credential_generation: &str,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    submit_with_anonymous_credentials(
        connection,
        HostJobRequest {
            operation_key: operation_key.into(),
            owner: owner(OwnerKind::Session, window_id, session_id),
            session_id: Some(session_id.into()),
            private_request: serde_json::to_vec(&private_request).unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some(connection_revision.into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        credential_generation,
    )
}

fn submit_with_anonymous_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
    credential_generation: &str,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    submit_with_credentials(
        connection,
        request,
        policy,
        credential_generation,
        CredentialMaterial {
            kind: CredentialKind::Anonymous as i32,
            access_key_id: Vec::new(),
            secret_access_key: Vec::new(),
            session_token: Vec::new(),
            expires_unix_seconds: None,
        },
    )
}

fn submit_with_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
    credential_generation: &str,
    material: CredentialMaterial,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let readiness = loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if let Some(readiness) = snapshot.credential_request {
            break readiness;
        }
        assert!(
            Instant::now() < deadline,
            "credential request did not arrive"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some(credential_generation.into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(material),
                unavailable_code: None,
            })
            .unwrap(),
        AckDisposition::Installed
    );
    connection.wait_for_terminal(&job).unwrap()
}

fn open_local_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
) -> (String, serde_json::Value) {
    open_session_terminal(connection, window_id, open_id, source, None)
}

fn open_remote_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    connection_revision: &str,
    credential_generation: &str,
) -> (String, serde_json::Value) {
    open_session_terminal(
        connection,
        window_id,
        open_id,
        source,
        Some((connection_revision, credential_generation)),
    )
}

fn open_session_terminal(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    remote: Option<(&str, &str)>,
) -> (String, serde_json::Value) {
    let request = HostJobRequest {
        operation_key: "hudi.open.v1".into(),
        owner: owner(OwnerKind::Open, window_id, open_id),
        session_id: None,
        private_request: br#"{}"#.to_vec(),
        source_reference: None,
        connection_revision: None,
        source_authority: Some(source),
        output_authority: None,
    };
    let terminal = if let Some((_, credential_generation)) = remote {
        submit_with_anonymous_credentials(
            connection,
            request,
            default_policy(),
            credential_generation,
        )
    } else {
        submit(connection, request, default_policy())
    };
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let result = connection.fetch_result(reference.clone()).unwrap();
    let private = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(
        connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );
    (session_id, private)
}

fn project(
    connection: &WorkerConnection,
    operation_key: &str,
    session_id: &str,
    request: serde_json::Value,
) -> serde_json::Value {
    let bytes = connection
        .project_retained(
            operation_key,
            session_id.into(),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn claim_json(
    connection: &WorkerConnection,
    terminal: prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
) -> serde_json::Value {
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let result = connection.fetch_result(reference.clone()).unwrap();
    let value = serde_json::from_slice(&result.private_result).unwrap();
    connection.acknowledge_result(reference).unwrap();
    value
}

struct ClaimedQuery {
    common: QueryRunEnvelopeV1,
    private: serde_json::Value,
}

fn claim_query(
    connection: &WorkerConnection,
    terminal: prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
) -> ClaimedQuery {
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let common =
        serde_json::from_slice(reference.query_run_envelope_json.as_deref().unwrap()).unwrap();
    let result = connection.fetch_result(reference.clone()).unwrap();
    let private = serde_json::from_slice(&result.private_result).unwrap();
    connection.acknowledge_result(reference).unwrap();
    ClaimedQuery { common, private }
}

fn page_request() -> serde_json::Value {
    serde_json::json!({"offset": 0, "limit": 500})
}

fn active_base_files(connection: &WorkerConnection, session_id: &str) -> serde_json::Value {
    project(
        connection,
        "hudi.artifacts.v1",
        session_id,
        serde_json::json!({"view": "activeBaseFiles", "offset": 0, "limit": 500}),
    )
}

fn decimal(value: &serde_json::Value) -> u64 {
    value
        .as_str()
        .unwrap_or_else(|| panic!("expected decimal string, got {value}"))
        .parse()
        .unwrap()
}

fn assert_succeeded(terminal: &prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot) {
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{:?}",
        terminal.failure
    );
}

fn assert_failed_with(
    terminal: &prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
    code: &str,
) {
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed,
        "{:?}",
        terminal.failure
    );
    assert_eq!(
        terminal
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some(code)
    );
}

fn default_policy() -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap()
}

fn owner(kind: OwnerKind, window_id: &str, owner_id: &str) -> OwnerReference {
    OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    }
}

fn local_table_source(source_reference: &str, table: &Path) -> SourceAuthority {
    let canonical_table = table.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::TableRoot as i32,
            canonical_path: canonical_table.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn remote_table_source(
    source_reference: &str,
    connection_revision: &str,
    server: &RemoteTableFixture,
) -> SourceAuthority {
    remote_table_source_with_endpoint(
        source_reference,
        connection_revision,
        &server.base_url(),
        "bucket",
        "",
        server.remote_key(),
    )
}

fn remote_table_source_with_endpoint(
    source_reference: &str,
    connection_revision: &str,
    endpoint: &str,
    bucket: &str,
    authorized_prefix: &str,
    selected_key: &str,
) -> SourceAuthority {
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Remote(Box::new(
            RemoteSourceAuthority {
                connection_id: Some("connection-remote-hudi".into()),
                connection_revision: Some(connection_revision.into()),
                credential_binding_id: Some("binding-remote-hudi".into()),
                mount_id: Some("mount-remote-hudi".into()),
                endpoint: Some(RemoteEndpoint {
                    kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                        base_url: Some(endpoint.into()),
                        signing_region: Some("us-east-1".into()),
                        default_bucket_region: Some("us-east-1".into()),
                    })),
                }),
                addressing: RemoteAddressing::PathStyle as i32,
                transport: RemoteTransportSecurity::HttpCleartext as i32,
                region_binding: Some(RemoteRegionBinding {
                    kind: Some(remote_region_binding::Kind::ConnectionDefault(
                        ConnectionDefaultRegion {},
                    )),
                }),
                bucket: Some(bucket.into()),
                authorized_prefix: Some(authorized_prefix.into()),
                selection_kind: RemoteSelectionKind::Table as i32,
                selected_key: Some(selected_key.into()),
            },
        ))),
    }
}

fn silo_source(source_reference: &str, connection_revision: &str) -> SourceAuthority {
    remote_table_source_with_endpoint(
        source_reference,
        connection_revision,
        &required_env("PRISENA_SILO_ENDPOINT"),
        &required_env("PRISENA_SILO_BUCKET"),
        &required_env("PRISENA_SILO_PREFIX"),
        &required_env("PRISENA_SILO_HUDI_TABLE"),
    )
}

fn silo_credentials() -> CredentialMaterial {
    CredentialMaterial {
        kind: CredentialKind::AwsStatic as i32,
        access_key_id: required_env("AWS_ACCESS_KEY_ID").into_bytes(),
        secret_access_key: required_env("AWS_SECRET_ACCESS_KEY").into_bytes(),
        session_token: std::env::var("AWS_SESSION_TOKEN")
            .unwrap_or_default()
            .into_bytes(),
        expires_unix_seconds: None,
    }
}

fn required_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is required"))
}

fn output_authority(
    parent: &Path,
    generation_id: &str,
    child_name: &str,
    window_id: &str,
) -> DelegatedOutputAuthority {
    let canonical_parent = parent.canonicalize().unwrap();
    let metadata = canonical_parent.metadata().unwrap();
    DelegatedOutputAuthority {
        authority_id: Some(format!("authority-{generation_id}")),
        owner_window_id: Some(window_id.into()),
        generation_id: Some(generation_id.into()),
        worker_group_id: Some(WORKER_GROUP.into()),
        process_epoch: Some(PROCESS_EPOCH.into()),
        function_id: Some("hudi.generate".into()),
        operation_key: Some("hudi.generate.v1".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(child_name.into()),
    }
}

struct NoopObserver;

impl GenerationObserver for NoopObserver {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }

    fn update(&self, _progress: WriterProgress) {}
}

fn fixture_archive(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/hudi")
        .join(format!("{name}.zip.fixture"))
}

/// Materializes one official Hudi fixture archive into a private directory,
/// skipping archive directory entries and macOS resource forks.
fn materialize_fixture(name: &str) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let table = temp.path().join("table");
    fs::create_dir(&table).unwrap();
    let bytes = fs::read(fixture_archive(name)).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let prefix = format!("{name}/");
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        if entry.is_dir() || !entry.name().starts_with(&prefix) {
            continue;
        }
        let relative = &entry.name()[prefix.len()..];
        if relative.is_empty() {
            continue;
        }
        let destination = table.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut payload = Vec::new();
        entry.read_to_end(&mut payload).unwrap();
        fs::write(destination, payload).unwrap();
    }
    (temp, table)
}

fn generated_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/default-worker")
        .join(name)
        .canonicalize()
        .unwrap()
}

/// A complete fake JVM helper closure: the launcher validates the process
/// hygiene the Worker promises, records every launch, streams the protocol,
/// and copies a table the pinned bundled helper generated once.
struct FakeHudiResources {
    root: tempfile::TempDir,
    _state: tempfile::TempDir,
    _inheritable_sentinel: OwnedFd,
    marker: PathBuf,
}

impl FakeHudiResources {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let marker = state.path().join("invocations");
        let sentinel_path = state.path().join("inheritable-sentinel");
        fs::write(&sentinel_path, b"must not reach the helper").unwrap();
        let sentinel_source = fs::File::open(&sentinel_path).unwrap();
        // SAFETY: F_DUPFD returns a new owned descriptor or a negative error.
        let sentinel_fd = unsafe { libc::fcntl(sentinel_source.as_raw_fd(), libc::F_DUPFD, 64) };
        assert!(sentinel_fd >= 64);
        // SAFETY: the descriptor was just created above. Clearing CLOEXEC is
        // deliberate test setup for the helper launcher's FD allowlist.
        assert_eq!(unsafe { libc::fcntl(sentinel_fd, libc::F_SETFD, 0) }, 0);
        // SAFETY: sentinel_fd is a fresh descriptor whose ownership transfers
        // exactly once to OwnedFd.
        let inheritable_sentinel = unsafe { OwnedFd::from_raw_fd(sentinel_fd) };
        for directory in ["licenses", "runtime", "runtime/bin", "runtime/lib"] {
            fs::create_dir(root.path().join(directory)).unwrap();
        }
        let launcher = root.path().join("runtime/bin/java");
        let script = format!(
            "#!/bin/sh\n\
             if [ -e '/dev/fd/{}' ]; then echo 'inherited descriptor' >&2; exit 19; fi\n\
             if [ \"$HOME\" != \"$TMPDIR\" ] || [ \"$PATH\" != '/nonexistent' ]; then exit 18; fi\n\
             while [ $# -gt 0 ] && [ \"$1\" != '-jar' ]; do shift; done\n\
             [ \"$1\" = '-jar' ] || exit 21\n\
             [ \"$3\" = 'hudi' ] || exit 22\n\
             [ \"$6\" = '--protocol=2' ] || exit 23\n\
             output=\"$4\"\n\
             table=\"$5\"\n\
             IFS= read -r header || exit 20\n\
             printf '%s\\n' \"$table\" >> '{}'\n\
             if [ \"$table\" = 'lineitem' ]; then while :; do :; done; fi\n\
             count=0\n\
             while IFS= read -r row; do count=$((count + 1)); done\n\
             case \"$table\" in\n\
               region) source='{}' ;;\n\
               nation) source='{}' ;;\n\
               *) echo 'forced helper failure' >&2; exit 9 ;;\n\
             esac\n\
             /bin/cp -R \"$source\" \"$output\" || exit 10\n\
             printf '{{\"rowsWritten\":%s}}\\n' \"$count\"\n",
            sentinel_fd,
            shell_path(&marker),
            shell_path(&generated_fixture("hudi-cow-region")),
            shell_path(&generated_fixture("hudi-cow-nation")),
        );
        fs::write(&launcher, script).unwrap();
        let mut permissions = fs::metadata(&launcher).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&launcher, permissions).unwrap();
        fs::write(root.path().join("runtime/lib/modules"), b"fake jimage\n").unwrap();
        fs::write(
            root.path().join("generator-writers.jar"),
            b"fake helper jar\n",
        )
        .unwrap();
        fs::write(root.path().join("dependencies.lock.json"), b"{}\n").unwrap();
        fs::write(
            root.path().join("THIRD_PARTY_NOTICES.md"),
            b"test-only notices\n",
        )
        .unwrap();
        fs::write(root.path().join("licenses/LICENSE.txt"), b"test license\n").unwrap();
        let files = [
            "THIRD_PARTY_NOTICES.md",
            "dependencies.lock.json",
            "generator-writers.jar",
            "licenses/LICENSE.txt",
            "runtime/bin/java",
            "runtime/lib/modules",
        ]
        .into_iter()
        .map(|relative| {
            serde_json::json!({
                "path": relative,
                "kind": "file",
                "sha256": sha256_file(&root.path().join(relative)),
            })
        })
        .collect::<Vec<_>>();
        fs::write(
            root.path().join("manifest.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "version": 2,
                "protocolVersion": 2,
                "architecture": resource_architecture(),
                "inputFingerprint": "a".repeat(64),
                "javaVersion": "17.0.20.1+1",
                "javaSource": "https://example.invalid/OpenJDK17U-jdk.tar.gz",
                "javaSourceSha256": "b".repeat(64),
                "mavenVersion": "3.9.11",
                "mavenSourceSha512": "c".repeat(128),
                "runtimeModules": ["java.se", "jdk.unsupported"],
                "files": files,
                "directories": ["licenses", "runtime", "runtime/bin", "runtime/lib"]
            }))
            .unwrap(),
        )
        .unwrap();
        Self {
            root,
            _state: state,
            _inheritable_sentinel: inheritable_sentinel,
            marker,
        }
    }

    fn jar(&self) -> PathBuf {
        self.root.path().join("generator-writers.jar")
    }
}

fn shell_path(path: &Path) -> String {
    let value = path.to_str().unwrap();
    assert!(!value.contains('\''));
    value.to_owned()
}

fn resource_architecture() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        value => value,
    }
}

fn sha256_file(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

struct RemoteTableFixture {
    address: std::net::SocketAddr,
    remote_key: String,
    state: Arc<Mutex<RemoteTableState>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct RemoteTableState {
    objects: BTreeMap<String, RemoteTableObject>,
}

struct RemoteTableObject {
    bytes: Vec<u8>,
    object_id: u64,
    revision: u64,
}

impl RemoteTableFixture {
    fn new(root: &Path, remote_key: &str) -> Self {
        let mut files = Vec::new();
        collect_files(root, root, &mut files);
        files.sort_by(|left, right| left.0.cmp(&right.0));
        let objects = files
            .into_iter()
            .enumerate()
            .map(|(ordinal, (relative, bytes))| {
                (
                    relative,
                    RemoteTableObject {
                        bytes,
                        object_id: ordinal as u64 + 1,
                        revision: 1,
                    },
                )
            })
            .collect();
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(RemoteTableState { objects }));
        let stop = Arc::new(AtomicBool::new(false));
        let server_state = Arc::clone(&state);
        let server_stop = Arc::clone(&stop);
        let server_key = remote_key.to_owned();
        let thread = std::thread::spawn(move || {
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let request_state = Arc::clone(&server_state);
                        let request_key = server_key.clone();
                        std::thread::spawn(move || {
                            serve_remote_table_request(stream, request_state, &request_key)
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            address,
            remote_key: remote_key.into(),
            state,
            stop,
            thread: Some(thread),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn remote_key(&self) -> &str {
        &self.remote_key
    }

    fn replace(&self, relative_path: &str, bytes: Vec<u8>) {
        let mut state = self.state.lock().unwrap();
        let object = state.objects.get_mut(relative_path).unwrap();
        object.bytes = bytes;
        object.revision += 1;
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Drop for RemoteTableFixture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn collect_files(root: &Path, current: &Path, files: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(current).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert!(!metadata.file_type().is_symlink());
        if metadata.is_dir() {
            collect_files(root, &path, files);
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|component| component.as_os_str().to_str().unwrap())
                .collect::<Vec<_>>()
                .join("/");
            files.push((relative, fs::read(path).unwrap()));
        }
    }
}

/// Serves the minimal S3 surface the contained Hudi binding uses: a
/// path-style ListObjectsV2 page over the bucket plus conditional HEAD and
/// ranged GET requests over individual objects.
fn serve_remote_table_request(
    mut stream: TcpStream,
    state: Arc<Mutex<RemoteTableState>>,
    remote_key: &str,
) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut request = Vec::new();
    let mut buffer = [0_u8; 4_096];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let Ok(read) = stream.read(&mut buffer) else {
            return;
        };
        if read == 0 || request.len() + read > 64 * 1024 {
            return;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let Ok(request) = std::str::from_utf8(&request) else {
        return;
    };
    let mut lines = request.split("\r\n");
    let Some(first) = lines.next() else {
        return;
    };
    let mut first = first.split_whitespace();
    let method = first.next().unwrap_or_default();
    let target = first.next().unwrap_or_default();
    let (path, query) = target
        .split_once('?')
        .map_or((target, ""), |(path, query)| (path, query));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect::<BTreeMap<_, _>>();
    let state = state.lock().unwrap();
    if method == "GET" && (path == "/bucket" || path == "/bucket/") {
        let parameters = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), percent_decode(value)))
            .collect::<BTreeMap<_, _>>();
        if parameters.get("list-type").map(String::as_str) != Some("2") {
            write_remote_response(&mut stream, 400, &[], None, 0, 0, None);
            return;
        }
        let prefix = parameters.get("prefix").cloned().unwrap_or_default();
        let body = list_objects_xml(&state, remote_key, &prefix);
        write_remote_response(&mut stream, 200, body.as_bytes(), None, 0, 0, None);
        return;
    }
    let path_prefix = format!("/bucket/{remote_key}/");
    let Some(relative) = path.strip_prefix(path_prefix.as_str()) else {
        write_remote_response(&mut stream, 404, &[], None, 0, 0, None);
        return;
    };
    let Some(object) = state.objects.get(relative) else {
        write_remote_response(&mut stream, 404, &[], None, 0, 0, None);
        return;
    };
    let etag = format!(
        "\"object-{}-revision-{}\"",
        object.object_id, object.revision
    );
    if headers
        .get("if-match")
        .is_some_and(|expected| expected != &etag)
    {
        write_remote_response(
            &mut stream,
            412,
            &[],
            None,
            object.object_id,
            object.revision,
            None,
        );
        return;
    }
    if method == "HEAD" {
        write_remote_response(
            &mut stream,
            200,
            &[],
            Some(object.bytes.len()),
            object.object_id,
            object.revision,
            None,
        );
        return;
    }
    if method != "GET" {
        write_remote_response(
            &mut stream,
            405,
            &[],
            None,
            object.object_id,
            object.revision,
            None,
        );
        return;
    }
    let Some(range) = headers.get("range") else {
        write_remote_response(
            &mut stream,
            200,
            &object.bytes,
            Some(object.bytes.len()),
            object.object_id,
            object.revision,
            None,
        );
        return;
    };
    let Some((start, end)) = parse_http_range(range, object.bytes.len()) else {
        write_remote_response(
            &mut stream,
            416,
            &[],
            None,
            object.object_id,
            object.revision,
            None,
        );
        return;
    };
    let content_range = format!("bytes {start}-{end}/{}", object.bytes.len());
    write_remote_response(
        &mut stream,
        206,
        &object.bytes[start..=end],
        Some(object.bytes.len()),
        object.object_id,
        object.revision,
        Some(&content_range),
    );
}

fn list_objects_xml(state: &RemoteTableState, remote_key: &str, prefix: &str) -> String {
    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
    );
    body.push_str("<Name>bucket</Name>");
    body.push_str(&format!("<Prefix>{}</Prefix>", xml_escape(prefix)));
    let mut count = 0;
    let mut contents = String::new();
    for (relative, object) in &state.objects {
        let key = format!("{remote_key}/{relative}");
        if !key.starts_with(prefix) {
            continue;
        }
        count += 1;
        contents.push_str(&format!(
            "<Contents><Key>{}</Key><LastModified>2025-09-17T12:00:00.000Z</LastModified><ETag>&quot;object-{}-revision-{}&quot;</ETag><Size>{}</Size><StorageClass>STANDARD</StorageClass></Contents>",
            xml_escape(&key),
            object.object_id,
            object.revision,
            object.bytes.len()
        ));
    }
    body.push_str(&format!(
        "<KeyCount>{count}</KeyCount><MaxKeys>1000</MaxKeys><IsTruncated>false</IsTruncated>"
    ));
    body.push_str(&contents);
    body.push_str("</ListBucketResult>");
    body
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn parse_http_range(value: &str, len: usize) -> Option<(usize, usize)> {
    let value = value.strip_prefix("bytes=")?;
    let (start, end) = value.split_once('-')?;
    let start = start.parse::<usize>().ok()?;
    let end = if end.is_empty() {
        len.checked_sub(1)?
    } else {
        end.parse::<usize>().ok()?
    };
    (start <= end && end < len).then_some((start, end))
}

#[allow(clippy::too_many_arguments)]
fn write_remote_response(
    stream: &mut TcpStream,
    status: u16,
    body: &[u8],
    object_len: Option<usize>,
    object_id: u64,
    revision: u64,
    content_range: Option<&str>,
) {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        412 => "Precondition Failed",
        416 => "Range Not Satisfiable",
        _ => "Error",
    };
    let content_length = if status == 200 && body.is_empty() {
        object_len.unwrap_or(0)
    } else {
        body.len()
    };
    let mut response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {content_length}\r\nETag: \"object-{object_id}-revision-{revision}\"\r\nLast-Modified: Wed, 17 Sep 2025 12:00:00 GMT\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
    );
    if let Some(content_range) = content_range {
        response.push_str(&format!("Content-Range: {content_range}\r\n"));
    }
    response.push_str("\r\n");
    let _ = stream.write_all(response.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}
