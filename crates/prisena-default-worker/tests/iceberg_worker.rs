#![cfg(feature = "format-iceberg")]

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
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
    FormatOptions, GenerationError, GenerationObserver, GenerationSpec, OutputFormat, ScaleFactor,
    TpchTable, WriterProgress, generate_iceberg,
};

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-iceberg-test-1";
const METADATA_RELATIVE: &str = "metadata/00001.metadata.json";

#[test]
fn metadata_only_fixtures_report_why_they_are_not_openable_local_tables() {
    let worker = ConnectedWorker::start();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/iceberg/metadata-only")
        .canonicalize()
        .unwrap();
    for (version, expected) in [
        ("v2", "icebergLocalReferenceUnavailable"),
        ("v3", "unsupportedIcebergVersion"),
    ] {
        let terminal = submit(
            &worker.connection,
            HostJobRequest {
                operation_key: "iceberg.open.v1".into(),
                owner: owner(
                    OwnerKind::Open,
                    "window-invalid-local",
                    &format!("open-{version}"),
                ),
                session_id: None,
                private_request: br#"{}"#.to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_table_source(
                    &format!("source-{version}"),
                    &root,
                    &root.join(format!("{version}.metadata.json")),
                )),
                output_authority: None,
            },
            default_policy(),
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
            Some(expected)
        );
    }
    worker.stop();
}

#[test]
fn public_worker_publishes_the_exact_iceberg_catalog_and_local_snapshot() {
    let worker = ConnectedWorker::start();
    let operations = worker
        .catalog
        .operations
        .iter()
        .filter(|operation| operation.operation_key.starts_with("iceberg."))
        .collect::<Vec<_>>();
    assert_eq!(operations.len(), 21);
    assert_eq!(
        operations
            .iter()
            .map(|operation| operation.function_id.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        21
    );

    let fixture = GeneratedFixture::new();
    let source = local_table_source("source-iceberg-local", fixture.table(), fixture.metadata());
    let (session_id, opened) = open_local_session(
        &worker.connection,
        "window-local",
        "open-local",
        source.clone(),
    );
    assert_eq!(opened["schemaVersion"], "prisena-iceberg-open-result-v1");
    assert_eq!(opened["overview"]["boundSnapshot"]["snapshotId"], "1");
    assert_eq!(opened["childStructure"]["parquet"], 1);
    assert_eq!(opened["childStructure"]["complete"], true);

    let snapshot = project(
        &worker.connection,
        "iceberg.snapshot.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(snapshot["overview"], opened["overview"]);
    let schema = project(
        &worker.connection,
        "iceberg.schema.v1",
        &session_id,
        page_request(),
    );
    assert!(decimal(&schema["total"]) >= 3);
    let specs = project(
        &worker.connection,
        "iceberg.partition-specs.v1",
        &session_id,
        page_request(),
    );
    assert_eq!(decimal(&specs["total"]), 1);
    let manifests = project(
        &worker.connection,
        "iceberg.manifests.v1",
        &session_id,
        serde_json::json!({"view": "artifacts", "offset": 0, "limit": 500}),
    );
    assert_eq!(decimal(&manifests["total"]), 1);
    let files = files(&worker.connection, &session_id);
    assert_eq!(decimal(&files["total"]), 1);
    let file_reference = active_file_reference(&files, "parquet");
    let child_schema = project(
        &worker.connection,
        "iceberg.child.parquet.structure.v1",
        &session_id,
        serde_json::json!({
            "fileReference": file_reference,
            "view": {"kind": "schema"}
        }),
    );
    assert!(!child_schema["fields"].as_array().unwrap().is_empty());
    let preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "iceberg.child.parquet.preview.v1",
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
            "iceberg.query.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 1);
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "5");
    assert_eq!(query.private["providerAudit"]["deniedMutations"], 0);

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
            .project_retained("iceberg.snapshot.v1", session_id, br#"{}"#.to_vec())
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
fn public_worker_generates_then_freshly_opens_and_queries_the_published_table() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-iceberg-options";
    let directory_name = "tpch-iceberg-options";
    let options = serde_json::json!({
        "dataFileRows": 2,
        "parquet": {
            "compression": "zstd",
            "rowGroupRows": 2,
            "pageKiB": 1,
            "pageRows": 1,
            "dictionary": true,
            "statistics": "page",
            "offsetIndex": true,
            "bloomColumns": "none",
            "bloomFpp": 0.01
        }
    });
    let request = serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region"],
        "formats": ["iceberg"],
        "formatOptions": {"iceberg": options}
    });
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "iceberg.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                parent.path(),
                generation_id,
                directory_name,
            )),
        },
        default_policy(),
    );
    assert_succeeded(&terminal);
    assert_eq!(
        GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
        GenerationOutputDisposition::Published
    );
    let reference = terminal.result.unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let envelope = result.generation_result.unwrap();
    assert_eq!(envelope.outputs.len(), 1);
    assert_eq!(envelope.outputs[0].format, "iceberg");
    assert_eq!(envelope.outputs[0].row_count, 5);
    let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-iceberg-generation-result-v1"
    );
    assert_eq!(private["formatOptions"], options);
    worker.connection.acknowledge_result(reference).unwrap();

    let table = parent.path().join(directory_name).join("iceberg/region");
    let metadata = table.join(METADATA_RELATIVE);
    assert!(metadata.is_file());
    let source = local_table_source("source-generated-iceberg", &table, &metadata);
    let (session_id, _) = open_local_session(
        &worker.connection,
        "window-generation",
        "open-generated-iceberg",
        source.clone(),
    );
    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "iceberg.query.v1",
            "window-generation",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
        ),
    );
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "5");
    worker.stop();
}

#[test]
fn public_worker_freezes_remote_closure_and_revalidates_fresh_credentials() {
    let worker = ConnectedWorker::start();
    let fixture = GeneratedFixture::new_remote();
    let remote = RemoteTableFixture::new(fixture.table(), fixture.remote_key());
    let connection_revision = "connection-revision-iceberg";
    let source = remote_table_source("source-remote-iceberg", connection_revision, &remote);
    let (session_id, opened) = open_remote_session(
        &worker.connection,
        "window-remote",
        "open-remote",
        source.clone(),
        connection_revision,
        "credential-open",
    );
    assert_eq!(opened["overview"]["boundSnapshot"]["snapshotId"], "1");
    assert!(
        opened["retainedAccount"]["icebergRetained"]["positiveObjectRevisions"]
            .as_u64()
            .unwrap()
            >= 4
    );
    assert!(opened["retainedAccount"]["icebergRetained"]["negativeObservations"].is_u64());
    assert_eq!(decimal(&files(&worker.connection, &session_id)["total"]), 1);

    let query = claim_query(
        &worker.connection,
        submit_remote_session_job(
            &worker.connection,
            "iceberg.query.v1",
            "window-remote",
            &session_id,
            &source,
            connection_revision,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
            "credential-query",
        ),
    );
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "5");

    let latest_source =
        remote_table_source("source-remote-iceberg-latest", connection_revision, &remote);
    let (latest_session, latest_opened) = open_remote_session(
        &worker.connection,
        "window-remote",
        "open-remote-latest",
        latest_source.clone(),
        connection_revision,
        "credential-open-latest",
    );
    assert_eq!(latest_opened["currentRevision"], opened["currentRevision"]);

    remote.replace(METADATA_RELATIVE, b"changed".to_vec());
    let failed = submit_remote_session_job(
        &worker.connection,
        "iceberg.query.v1",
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

    assert_eq!(
        worker
            .connection
            .revoke_connection_revision(connection_revision.into(), "revoke-iceberg-1".into(),)
            .unwrap(),
        AckDisposition::Installed
    );
    let revoked = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "iceberg.query.v1".into(),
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
fn public_worker_rejects_a_manifest_outside_the_authorized_remote_table() {
    let worker = ConnectedWorker::start();
    let fixture = GeneratedFixture::new_remote();
    let outsider = format!(
        "s3://bucket/{}/metadata/snapshot.avro",
        "x".repeat(fixture.remote_key().len())
    );
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.metadata()).unwrap()).unwrap();
    metadata["snapshots"][0]["manifest-list"] = outsider.into();
    fs::write(
        fixture.metadata(),
        serde_json::to_vec_pretty(&metadata).unwrap(),
    )
    .unwrap();
    let remote = RemoteTableFixture::new(fixture.table(), fixture.remote_key());
    let source = remote_table_source(
        "source-remote-iceberg-outside",
        "connection-revision-iceberg-outside",
        &remote,
    );
    let terminal = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "iceberg.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-outside"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "metadataRelativePath": METADATA_RELATIVE
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        default_policy(),
        "credential-open-outside",
    );
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed
    );
    assert_eq!(
        terminal.failure.and_then(|failure| failure.code),
        Some("sourceOutsideScope".into())
    );
    worker.stop();
}

#[test]
fn public_worker_cancels_generation_and_surfaces_worker_loss() {
    let mut worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-iceberg-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "iceberg.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["iceberg"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    generation_id,
                    "tpch-iceberg-canceled",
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
    assert_eq!(
        worker
            .connection
            .cancel_job(None, Some(job.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    let terminal = worker.connection.wait_for_terminal(&job).unwrap();
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Canceled
    );
    assert!(!parent.path().join("tpch-iceberg-canceled").exists());

    worker.kill();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.connection.is_live() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    assert_eq!(
        worker.connection.poll_jobs(vec![job]).unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    worker.stop();
}

#[test]
#[ignore = "requires the pinned Silo controller environment"]
fn silo_default_worker_iceberg_round_trip() {
    let worker = ConnectedWorker::start();
    let revision = "revision-silo-iceberg";
    let source = silo_source("source-silo-iceberg", revision);
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "iceberg.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo-iceberg"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "metadataRelativePath": METADATA_RELATIVE
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-iceberg-open",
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
    assert_eq!(opened["overview"]["boundSnapshot"]["snapshotId"], "41");
    assert_eq!(opened["childStructure"]["parquet"], 1);
    assert!(
        opened["retainedAccount"]["icebergRetained"]["positiveObjectRevisions"]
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
                operation_key: "iceberg.query.v1".into(),
                owner: owner(OwnerKind::Session, "window-silo", &session_id),
                session_id: Some(session_id.clone()),
                private_request: serde_json::to_vec(
                    &serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
                )
                .unwrap(),
                source_reference: source.source_reference.clone(),
                connection_revision: Some(revision.into()),
                source_authority: None,
                output_authority: None,
            },
            default_policy(),
            "credential-silo-iceberg-query",
            silo_credentials(),
        ),
    );
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "3");
    assert_eq!(decimal(&files(&worker.connection, &session_id)["total"]), 1);
    worker.stop();
}

#[test]
#[ignore = "requires the pinned Silo controller environment with its endpoint stopped"]
fn silo_default_worker_iceberg_endpoint_unavailable_is_typed() {
    let worker = ConnectedWorker::start();
    let source = silo_source(
        "source-silo-iceberg-stopped",
        "revision-silo-iceberg-stopped",
    );
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "iceberg.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo-iceberg-stopped"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "metadataRelativePath": METADATA_RELATIVE
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-iceberg-stopped",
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
            feature = "format-paimon"
        )))]
        let (catalog, adapter) =
            prisena_default_worker::iceberg_adapter_runtime_for_tests(&platform).unwrap();
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            not(feature = "format-delta")
        ))]
        let (catalog, adapter) =
            prisena_default_worker::parquet_csv_avro_orc_paimon_iceberg_adapter_runtime_for_tests(
                &platform,
            )
            .unwrap();
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-delta",
            not(feature = "format-hudi")
        ))]
        let (catalog, adapter) =
            prisena_default_worker::parquet_csv_avro_orc_paimon_iceberg_delta_adapter_runtime_for_tests(
                &platform,
            )
            .unwrap();
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-delta",
            feature = "format-hudi"
        ))]
        let (catalog, adapter) =
            prisena_default_worker::parquet_csv_avro_orc_paimon_iceberg_delta_hudi_adapter_runtime_for_tests(
                &platform,
            )
            .unwrap();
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
    open_session_terminal(
        connection,
        window_id,
        open_id,
        source,
        default_policy(),
        None,
    )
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
        default_policy(),
        Some((connection_revision, credential_generation)),
    )
}

fn open_session_terminal(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    policy: FrozenHostJobPolicy,
    remote: Option<(&str, &str)>,
) -> (String, serde_json::Value) {
    let private_request = if remote.is_some() {
        serde_json::to_vec(&serde_json::json!({
            "metadataRelativePath": METADATA_RELATIVE
        }))
        .unwrap()
    } else {
        br#"{}"#.to_vec()
    };
    let request = HostJobRequest {
        operation_key: "iceberg.open.v1".into(),
        owner: owner(OwnerKind::Open, window_id, open_id),
        session_id: None,
        private_request,
        source_reference: None,
        connection_revision: None,
        source_authority: Some(source),
        output_authority: None,
    };
    let terminal = if let Some((_, credential_generation)) = remote {
        submit_with_anonymous_credentials(connection, request, policy, credential_generation)
    } else {
        submit(connection, request, policy)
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
    serde_json::json!({"offset": 0, "limit": 10_000})
}

fn files(connection: &WorkerConnection, session_id: &str) -> serde_json::Value {
    project(connection, "iceberg.files.v1", session_id, page_request())
}

fn active_file_reference(page: &serde_json::Value, format: &str) -> String {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["membership"] == "active" && item["fileFormat"] == format)
        .and_then(|item| item["fileRef"].as_str())
        .unwrap_or_else(|| panic!("missing active {format} child in {page}"))
        .to_owned()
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

fn local_table_source(source_reference: &str, table: &Path, metadata: &Path) -> SourceAuthority {
    let canonical_table = table.canonicalize().unwrap();
    let canonical_metadata = metadata.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::TableRootWithMetadata as i32,
            canonical_path: canonical_table.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: canonical_metadata.as_os_str().as_bytes().to_vec(),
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
                connection_id: Some("connection-remote-iceberg".into()),
                connection_revision: Some(connection_revision.into()),
                credential_binding_id: Some("binding-remote-iceberg".into()),
                mount_id: Some("mount-remote-iceberg".into()),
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
    let metadata = required_env("PRISENA_SILO_ICEBERG_METADATA");
    let table = metadata
        .strip_suffix(&format!("/{METADATA_RELATIVE}"))
        .unwrap_or_else(|| panic!("PRISENA_SILO_ICEBERG_METADATA must end in {METADATA_RELATIVE}"));
    remote_table_source_with_endpoint(
        source_reference,
        connection_revision,
        &required_env("PRISENA_SILO_ENDPOINT"),
        &required_env("PRISENA_SILO_BUCKET"),
        &required_env("PRISENA_SILO_PREFIX"),
        table,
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
) -> DelegatedOutputAuthority {
    let canonical_parent = parent.canonicalize().unwrap();
    let metadata = canonical_parent.metadata().unwrap();
    DelegatedOutputAuthority {
        authority_id: Some(format!("authority-{generation_id}")),
        owner_window_id: Some("window-generation".into()),
        generation_id: Some(generation_id.into()),
        worker_group_id: Some(WORKER_GROUP.into()),
        process_epoch: Some(PROCESS_EPOCH.into()),
        function_id: Some("iceberg.generate".into()),
        operation_key: Some("iceberg.generate.v1".into()),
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

struct GeneratedFixture {
    _directory: tempfile::TempDir,
    table: PathBuf,
    metadata: PathBuf,
    remote_key: Option<String>,
}

impl GeneratedFixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Iceberg],
            format_options: FormatOptions::default(),
        };
        let outputs =
            generate_iceberg(&spec, directory.path(), directory.path(), &NoopObserver).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].row_count, 5);
        let table = directory.path().join("iceberg/region");
        let metadata = table.join(METADATA_RELATIVE);
        assert!(metadata.is_file());
        Self {
            _directory: directory,
            table,
            metadata,
            remote_key: None,
        }
    }

    fn new_remote() -> Self {
        let mut fixture = Self::new();
        let local_uri = url::Url::from_directory_path(&fixture.table)
            .unwrap()
            .to_string();
        let local_uri = local_uri.trim_end_matches('/');
        let prefix = "s3://bucket/";
        assert!(local_uri.len() > prefix.len());
        let remote_key = "r".repeat(local_uri.len() - prefix.len());
        let remote_uri = format!("{prefix}{remote_key}");
        assert_eq!(local_uri.len(), remote_uri.len());
        rewrite_tree_uri(&fixture.table, local_uri.as_bytes(), remote_uri.as_bytes());
        fixture.remote_key = Some(remote_key);
        fixture
    }

    fn table(&self) -> &Path {
        &self.table
    }

    fn metadata(&self) -> &Path {
        &self.metadata
    }

    fn remote_key(&self) -> &str {
        self.remote_key.as_deref().unwrap()
    }
}

fn rewrite_tree_uri(root: &Path, from: &[u8], to: &[u8]) {
    assert_eq!(from.len(), to.len());
    let mut paths = Vec::new();
    collect_file_paths(root, &mut paths);
    let mut replacements = 0;
    for path in paths {
        let mut bytes = fs::read(&path).unwrap();
        let mut offset = 0;
        while let Some(index) = bytes[offset..]
            .windows(from.len())
            .position(|window| window == from)
        {
            let start = offset + index;
            bytes[start..start + from.len()].copy_from_slice(to);
            replacements += 1;
            offset = start + from.len();
        }
        fs::write(path, bytes).unwrap();
    }
    assert!(
        replacements >= 4,
        "all Iceberg absolute paths must be rebound"
    );
}

fn collect_file_paths(current: &Path, paths: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(current).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert!(!metadata.file_type().is_symlink());
        if metadata.is_dir() {
            collect_file_paths(&path, paths);
        } else if metadata.is_file() {
            paths.push(path);
        }
    }
}

struct RemoteTableFixture {
    address: std::net::SocketAddr,
    remote_key: String,
    state: Arc<Mutex<RemoteTableState>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct RemoteTableState {
    objects: std::collections::BTreeMap<String, RemoteTableObject>,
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
        let path_prefix = format!("/bucket/{remote_key}/");
        let thread = std::thread::spawn(move || {
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let request_state = Arc::clone(&server_state);
                        let request_prefix = path_prefix.clone();
                        std::thread::spawn(move || {
                            serve_remote_table_request(stream, request_state, &request_prefix)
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

fn serve_remote_table_request(
    mut stream: TcpStream,
    state: Arc<Mutex<RemoteTableState>>,
    path_prefix: &str,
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
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let Some(relative) = path.strip_prefix(path_prefix) else {
        write_remote_response(&mut stream, 404, &[], None, 0, 0, None);
        return;
    };
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let state = state.lock().unwrap();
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
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {content_length}\r\nETag: \"object-{object_id}-revision-{revision}\"\r\nLast-Modified: Wed, 17 Sep 2025 12:00:00 GMT\r\nx-amz-version-id: version-{object_id}-{revision}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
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
