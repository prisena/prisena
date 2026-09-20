#![cfg(feature = "format-orc")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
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
    RemoteTransportSecurity, ResultDisposition, SourceAuthority, SupplyCredentialsRequest,
    remote_endpoint, remote_region_binding, source_authority,
};
use prisena_format_plugin_contract::{
    ArtifactIdentity, PlatformIdentity, QueryRunEnvelopeV1, Sha256Digest, WorkerJobSettingsV1,
    WorkerOpenReadPolicyV1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostJobRequest, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use prisena_format_worker_runtime::{
    GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobRuntimePolicy,
};
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro"
))]
use prisena_generator::{
    AvroCodec, FormatOptions, OutputFormat, ScaleFactor, TpchTable, generate_avro, generate_parquet,
};
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, OrcRuntime, WriterProgress, generate_orc,
};
use sha2::{Digest, Sha256};

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-orc-test-1";

#[test]
fn cold_workbench_opens_orc_through_the_production_worker() {
    use prisena_core::{
        FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, ProcessWorkbenchRuntime,
    };
    let process = Arc::new(ProcessWorkbenchRuntime::default());
    let workbench = process.create_workbench("window-cold-orc").unwrap();
    workbench
        .accept_local_source(
            "orc.open.v1",
            "cold-orc",
            LocalSourceSelection::StandaloneFile(&region_fixture()),
        )
        .unwrap();
    assert_eq!(
        process
            .worker_registry()
            .worker_policy_status()
            .unwrap()
            .applied_revision,
        None
    );

    let worker = ConnectedWorker::start();
    let connection = Arc::new(worker.connection);
    process
        .worker_registry()
        .register_connection(
            WORKER_GROUP.into(),
            "entry-cold-orc".into(),
            format!("entry-cold-orc:{PROCESS_EPOCH}"),
            Arc::clone(&connection),
        )
        .unwrap();
    let submitted = workbench
        .submit_job(
            "orc.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "cold-orc".into(),
            },
            PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
            default_policy(),
        )
        .unwrap();
    let job_id = submitted.job_id.unwrap();
    let terminal = connection
        .wait_for_terminal(&prisena_format_plugin_contract::grpc_wire::JobReference {
            job_id: Some(job_id.clone()),
        })
        .unwrap();
    assert_succeeded(&terminal);
    let result = workbench.fetch_result(&job_id).unwrap().unwrap();
    let opened: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(opened["schemaVersion"], "prisena-orc-open-result-v1");
    assert_eq!(opened["overview"]["rows"], 5);
    assert_eq!(opened["overview"]["compression"], "ZLIB");
    assert!(
        opened["structureCoverage"]["bloomStreams"]
            .as_u64()
            .unwrap()
            > 0
    );
    let receipt = workbench
        .accept_decoded_result(&job_id, terminal.result.unwrap())
        .unwrap();
    assert!(receipt.attachment.is_some());
    workbench.shutdown().unwrap();
    connection.shutdown().unwrap();
    worker.thread.unwrap().join().unwrap().unwrap();
}

#[test]
fn public_worker_runs_the_complete_local_orc_session() {
    let worker = ConnectedWorker::start();
    let source = local_source("source-local-complete", &region_fixture());
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            result_rows: 2,
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();

    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-local", "open-local"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let opened = worker.connection.fetch_result(reference.clone()).unwrap();
    let opened: serde_json::Value = serde_json::from_slice(&opened.private_result).unwrap();
    assert_eq!(opened["schemaVersion"], "prisena-orc-open-result-v1");
    assert_eq!(opened["overview"]["rows"], 5);
    assert_eq!(opened["overview"]["compression"], "ZLIB");
    assert_eq!(opened["structureCoverage"]["stripes"], 1);
    assert!(opened["structureCoverage"]["streams"].as_u64().unwrap() > 0);
    assert!(
        opened["structureCoverage"]["rowIndexStreams"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        opened["structureCoverage"]["bloomStreams"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(opened["retainedAccount"]["scope"], "workerSession");
    assert_eq!(
        opened["retainedAccount"]["measurement"],
        "orcSchemaStripeStreamArenaV1"
    );
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );

    let schema = project(
        &worker.connection,
        "orc.schema.v1",
        &session_id,
        serde_json::json!({"offset": 0, "limit": 10_000}),
    );
    assert!(schema["total"].as_u64().unwrap() >= 4);
    assert!(
        schema["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| { node["fieldName"] == "r_regionkey" && node["typeFamily"] == "number" })
    );

    let stripes = project(
        &worker.connection,
        "orc.stripes.v1",
        &session_id,
        serde_json::json!({"offset": 0, "limit": 10_000}),
    );
    assert_eq!(stripes["total"], 1);
    assert_eq!(stripes["items"][0]["rows"], 5);
    let columns = project(
        &worker.connection,
        "orc.streams.v1",
        &session_id,
        serde_json::json!({
            "view": "columns",
            "stripeOrdinal": 0,
            "offset": 0,
            "limit": 10_000
        }),
    );
    assert!(columns["total"].as_u64().unwrap() >= 4);
    let streams = project(
        &worker.connection,
        "orc.streams.v1",
        &session_id,
        serde_json::json!({
            "view": "streams",
            "stripeOrdinal": 0,
            "offset": 0,
            "limit": 10_000
        }),
    );
    let stream_items = streams["items"].as_array().unwrap();
    assert!(
        stream_items
            .iter()
            .any(|stream| stream["kind"] == "ROW_INDEX")
    );
    assert!(stream_items.iter().any(|stream| {
        matches!(
            stream["kind"].as_str(),
            Some("BLOOM_FILTER" | "BLOOM_FILTER_UTF8")
        )
    }));

    let quick_look = project(
        &worker.connection,
        "orc.quick-look.v1",
        &session_id,
        serde_json::json!({"subject": {"kind": "target"}, "detail": "folded"}),
    );
    assert_eq!(quick_look["coverage"]["kind"], "complete");
    assert!(!quick_look["cells"].as_array().unwrap().is_empty());

    let preview = submit_session_job(
        &worker.connection,
        "orc.preview.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"offset": 1, "limit": 3}),
        policy,
    );
    let preview = claim_json(&worker.connection, preview);
    assert_eq!(preview["totalRows"], 5);
    assert_eq!(preview["rows"].as_array().unwrap().len(), 3);
    assert_eq!(preview["columns"][0]["name"], "r_regionkey");

    for kind in ["ROW_INDEX", "BLOOM_FILTER"] {
        let stream = stream_items
            .iter()
            .find(|stream| {
                stream["kind"] == kind
                    || (kind == "BLOOM_FILTER" && stream["kind"] == "BLOOM_FILTER_UTF8")
            })
            .unwrap();
        let detail = submit_session_job(
            &worker.connection,
            "orc.stream-introspect.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({
                "stripeOrdinal": stream["stripeOrdinal"],
                "streamOrdinal": stream["streamOrdinal"],
                "offset": 0,
                "limit": 500
            }),
            policy,
        );
        let detail = claim_json(&worker.connection, detail);
        assert!(detail["sampledBytes"].as_u64().unwrap() > 0);
        assert!(detail["sampledBytes"].as_u64().unwrap() <= 64);
        assert!(!detail["storedSampleBase64"].as_str().unwrap().is_empty());
        assert!(detail["storageEntries"]["total"].as_u64().unwrap() > 0);
        assert!(
            detail["storageEntries"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| matches!(
                    entry["kind"].as_str(),
                    Some("compressedChunk" | "originalChunk")
                ))
        );
        if kind == "ROW_INDEX" {
            assert!(detail["rowIndexEntries"]["total"].as_u64().unwrap() > 0);
        } else {
            assert!(detail["bloomEntries"]["total"].as_u64().unwrap() > 0);
        }
    }

    let uncompressed_source = local_source("source-uncompressed", &uncompressed_fixture());
    let uncompressed_session = open_session(
        &worker.connection,
        "window-local",
        "open-uncompressed",
        uncompressed_source.clone(),
        policy,
    );
    let uncompressed_streams = project(
        &worker.connection,
        "orc.streams.v1",
        &uncompressed_session,
        serde_json::json!({
            "view": "streams",
            "stripeOrdinal": 0,
            "offset": 0,
            "limit": 10_000
        }),
    );
    let data_stream = uncompressed_streams["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stream| stream["kind"] == "DATA")
        .unwrap();
    let uncompressed_detail = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "orc.stream-introspect.v1",
            "window-local",
            &uncompressed_session,
            &uncompressed_source,
            serde_json::json!({
                "stripeOrdinal": data_stream["stripeOrdinal"],
                "streamOrdinal": data_stream["streamOrdinal"],
                "offset": 0,
                "limit": 500
            }),
            policy,
        ),
    );
    assert_eq!(
        uncompressed_detail["storageEntries"]["items"][0]["kind"],
        "uncompressedExtent"
    );
    assert_eq!(
        worker
            .connection
            .release_session(
                owner(OwnerKind::Session, "window-local", &uncompressed_session,),
                uncompressed_session,
            )
            .unwrap(),
        AckDisposition::Released
    );

    let query = submit_session_job(
        &worker.connection,
        "orc.query.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"sql": "select * from data order by r_regionkey"}),
        policy,
    );
    assert_succeeded(&query);
    let query_reference = query.result.unwrap();
    let common: QueryRunEnvelopeV1 =
        serde_json::from_slice(query_reference.query_run_envelope_json.as_deref().unwrap())
            .unwrap();
    assert_eq!(common.engine.engine_id, "datafusion");
    assert_eq!(common.result_coverage.total_rows, 5);
    assert_eq!(common.result_coverage.retained_rows, 2);
    assert!(common.result_coverage.complete_execution);
    let query_result = worker
        .connection
        .fetch_result(query_reference.clone())
        .unwrap();
    let query_result: serde_json::Value =
        serde_json::from_slice(&query_result.private_result).unwrap();
    assert_eq!(query_result["output"]["execution"]["totalRows"], 5);
    assert_eq!(
        query_result["output"]["execution"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    worker
        .connection
        .acknowledge_result(query_reference)
        .unwrap();

    let operation_keys = worker
        .connection
        .operation_declarations()
        .filter(|operation| operation.operation_key.starts_with("orc."))
        .map(|operation| operation.operation_key.clone())
        .collect::<BTreeSet<_>>();
    let expected = [
        "orc.generate.v1",
        "orc.open.v1",
        "orc.preview.v1",
        "orc.query.v1",
        "orc.quick-look.v1",
        "orc.recognize.v1",
        "orc.schema.v1",
        "orc.stream-introspect.v1",
        "orc.streams.v1",
        "orc.stripes.v1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<BTreeSet<_>>();
    assert_eq!(operation_keys, expected);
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
            .project_retained(
                "orc.schema.v1",
                session_id,
                br#"{"offset":0,"limit":1}"#.to_vec(),
            )
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
fn public_worker_rejects_invalid_sources_budgets_and_local_revision_drift() {
    let worker = ConnectedWorker::start();
    let directory = tempfile::tempdir().unwrap();
    let source_path = directory.path().join("data.orc");
    fs::copy(region_fixture(), &source_path).unwrap();
    let source = local_source("source-revision", &source_path);
    let session = open_session(
        &worker.connection,
        "window-revision",
        "open-revision",
        source.clone(),
        default_policy(),
    );
    fs::OpenOptions::new()
        .append(true)
        .open(&source_path)
        .unwrap()
        .write_all(b"changed")
        .unwrap();
    let drifted = submit_session_job(
        &worker.connection,
        "orc.preview.v1",
        "window-revision",
        &session,
        &source,
        serde_json::json!({"offset": 0, "limit": 1}),
        default_policy(),
    );
    assert_failed_with(&drifted, "sourceChanged");

    let table_root = tempfile::tempdir().unwrap();
    fs::create_dir(table_root.path().join("data")).unwrap();
    fs::copy(region_fixture(), table_root.path().join("data/part.orc")).unwrap();
    let table_session = open_session_with_request(
        &worker.connection,
        "window-table",
        "open-table",
        local_table_source("source-table", table_root.path()),
        serde_json::json!({"tableMember": "data/part.orc"}),
        default_policy(),
    );
    assert_eq!(
        project(
            &worker.connection,
            "orc.stripes.v1",
            &table_session,
            serde_json::json!({"offset": 0, "limit": 1}),
        )["total"],
        1
    );
    let escaped = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-table", "open-escape"),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "../outside.orc"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_table_source("source-escape", table_root.path())),
            output_authority: None,
        },
        default_policy(),
    );
    assert_failed_with(&escaped, "invalidSource");

    let malformed_path = directory.path().join("malformed.orc");
    fs::write(&malformed_path, b"not an ORC file").unwrap();
    let malformed = open_failure(
        &worker.connection,
        "malformed",
        &malformed_path,
        serde_json::json!({}),
    );
    assert_failed_with(&malformed, "orcCaptureFailed");

    let mut budget = serde_json::to_value(prisena_model::OpenBudgetPolicy::default().orc).unwrap();
    budget["storedSectionBytes"] = serde_json::json!(1);
    let bounded = open_failure(
        &worker.connection,
        "bounded",
        &region_fixture(),
        serde_json::json!({"openBudget": budget}),
    );
    assert_failed_with(&bounded, "orcCaptureFailed");

    let invalid = open_failure(
        &worker.connection,
        "invalid-budget",
        &region_fixture(),
        serde_json::json!({
            "openBudget": {
                "subjectRetainedBytes": 0,
                "compressionBlockBytes": 1,
                "types": 1,
                "stripes": 1,
                "streamsPerStripe": 1,
                "storedSectionBytes": 1,
                "decodedSectionBytes": 1,
                "protobufFields": 1,
                "protobufLengthBytes": 1
            }
        }),
    );
    assert_failed_with(&invalid, "invalidOpenBudget");
    worker.stop();
}

#[test]
fn public_worker_uses_fresh_remote_credentials_and_rejects_revision_drift() {
    let worker = ConnectedWorker::start();
    let remote = RemoteFixture::new(fs::read(region_fixture()).unwrap());
    let source = remote_source("source-remote", "connection-revision-remote", &remote);
    let policy = default_policy();
    let opened = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
        "credential-generation-open",
    );
    assert_succeeded(&opened);
    let reference = opened.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(result["overview"]["rows"], 5);
    worker.connection.acknowledge_result(reference).unwrap();

    let query = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.query.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(
                &serde_json::json!({"sql": "select count(*) as rows from data"}),
            )
            .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-query",
    );
    assert_succeeded(&query);
    claim(&worker.connection, query);

    remote.advance_revision(fs::read(nation_fixture()).unwrap());
    let drifted = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id),
            private_request: serde_json::to_vec(&serde_json::json!({"offset": 0, "limit": 1}))
                .unwrap(),
            source_reference: source.source_reference,
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-drift",
    );
    assert_failed_with(&drifted, "sourceChanged");

    let unavailable = submit_with_unavailable_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-unavailable"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_source(
                "source-unavailable",
                "connection-revision-remote",
                &remote,
            )),
            output_authority: None,
        },
        policy,
    );
    assert_failed_with(&unavailable, "credentialUnavailable");
    worker.stop();
}

#[test]
fn public_worker_owns_the_exact_native_helper_and_drains_cancel_and_failure() {
    let resources = FakeOrcResources::new();
    fs::write(resources.root.path().join("unexpected"), b"extra").unwrap();
    assert_eq!(
        OrcRuntime::admit_resource_root(resources.root.path())
            .unwrap_err()
            .code,
        "runtimeIdentityMismatch"
    );
    fs::remove_file(resources.root.path().join("unexpected")).unwrap();
    let helper = OrcRuntime::admit_resource_root(resources.root.path()).unwrap();
    assert_eq!(helper.protocol_version(), 2);
    assert_eq!(helper.orc_version(), "2.3.1");
    let direct_output = tempfile::tempdir().unwrap();
    let direct_spec: GenerationSpec = serde_json::from_value(serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region", "nation"],
        "formats": ["orc"]
    }))
    .unwrap();
    let direct = generate_orc(&direct_spec, direct_output.path(), &helper, &Observer).unwrap();
    assert_eq!(direct.len(), 2);
    fs::remove_file(&resources.marker).unwrap();
    let worker = ConnectedWorker::start_with_helper(helper);

    let inspect_source = local_source("source-no-helper", &region_fixture());
    let inspect_session = open_session(
        &worker.connection,
        "window-helper",
        "open-no-helper",
        inspect_source.clone(),
        default_policy(),
    );
    let inspected = submit_session_job(
        &worker.connection,
        "orc.query.v1",
        "window-helper",
        &inspect_session,
        &inspect_source,
        serde_json::json!({"sql": "select count(*) from data"}),
        default_policy(),
    );
    assert_succeeded(&inspected);
    claim(&worker.connection, inspected);
    assert!(
        !resources.marker.exists(),
        "inspect/query launched the helper"
    );

    let output_parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-orc-success";
    let generated = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", generation_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["orc"]
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                output_parent.path(),
                generation_id,
                "tpch-orc",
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
    assert_eq!(
        generated_result
            .generation_result
            .as_ref()
            .unwrap()
            .outputs
            .len(),
        1
    );
    let private: serde_json::Value =
        serde_json::from_slice(&generated_result.private_result).unwrap();
    assert_eq!(private["container"], "orcFile");
    assert_eq!(private["readback"], "checkedOrcReader");
    assert_eq!(private["helper"]["protocolVersion"], 2);
    assert_eq!(private["helper"]["orcVersion"], "2.3.1");
    assert_eq!(private["helper"]["inputFingerprint"], "a".repeat(64));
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
    assert!(
        output_parent
            .path()
            .join("tpch-orc/orc/region.orc")
            .is_file()
    );

    let failed_id = "generation-orc-failure";
    let failed = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", failed_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["supplier"],
                "formats": ["orc"]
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

    let cancel_id = "generation-orc-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "orc.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-helper", cancel_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["orc"]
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
        .open(resources.writer())
        .unwrap()
        .write_all(b"\n# changed\n")
        .unwrap();
    let tampered_id = "generation-orc-tampered";
    let tampered = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-helper", tampered_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["orc"]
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
fn unclaimed_orc_session_expires_and_worker_loss_fences_projections() {
    let mut worker = ConnectedWorker::start();
    let expiry_policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            unclaimed_result_seconds: 5,
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "orc.open.v1".into(),
                owner: owner(OwnerKind::Open, "window-expiry", "open-expiry"),
                session_id: None,
                private_request: br#"{}"#.to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source("source-expiry", &region_fixture())),
                output_authority: None,
            },
            expiry_policy,
        )
        .unwrap();
    let open_job = worker
        .connection
        .submit_prepared(&prepared)
        .unwrap()
        .job
        .unwrap();
    let terminal = worker.connection.wait_for_terminal(&open_job).unwrap();
    assert_succeeded(&terminal);
    let session_id = terminal
        .result
        .as_ref()
        .and_then(|result| result.published_session.as_ref())
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(7);
    loop {
        let snapshot = worker
            .connection
            .poll_jobs(vec![open_job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if ResultDisposition::try_from(snapshot.result_disposition).unwrap()
            == ResultDisposition::Expired
        {
            break;
        }
        assert!(Instant::now() < deadline, "result receipt did not expire");
        std::thread::sleep(Duration::from_millis(25));
    }
    let release_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match worker.connection.project_retained(
            "orc.schema.v1",
            session_id.clone(),
            br#"{"offset":0,"limit":1}"#.to_vec(),
        ) {
            Err(WorkerConnectionError::NotFound) => break,
            Ok(_) if Instant::now() < release_deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            outcome => panic!("expired ORC Session was not released: {outcome:?}"),
        }
    }

    let live_session = open_session(
        &worker.connection,
        "window-loss",
        "open-loss",
        local_source("source-loss", &region_fixture()),
        default_policy(),
    );
    worker.kill();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.connection.is_live() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    assert_eq!(
        worker
            .connection
            .project_retained(
                "orc.schema.v1",
                live_session,
                br#"{"offset":0,"limit":1}"#.to_vec(),
            )
            .unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    worker.stop();
}

#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro"
))]
#[test]
fn grouped_parquet_csv_avro_orc_catalog_shares_admission_and_epoch_loss() {
    let mut worker = ConnectedWorker::start();
    let orc_session = open_session(
        &worker.connection,
        "window-orc",
        "open-orc",
        local_source("source-grouped-orc", &region_fixture()),
        default_policy(),
    );

    let csv_root = tempfile::tempdir().unwrap();
    let csv_path = csv_root.path().join("region.csv");
    fs::write(
        &csv_path,
        b"r_regionkey,r_name,r_comment\n0,AFRICA,comment\n",
    )
    .unwrap();
    let csv_session = open_format_session(
        &worker.connection,
        "csv.open.v1",
        "window-csv",
        "open-csv",
        local_source("source-grouped-csv", &csv_path),
        serde_json::json!({}),
        default_policy(),
    );

    let avro_root = tempfile::tempdir().unwrap();
    let mut avro_options = FormatOptions::default();
    avro_options.avro.codec = AvroCodec::Null;
    let avro_outputs = generate_avro(
        &GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Avro],
            format_options: avro_options,
        },
        avro_root.path(),
        &Observer,
    )
    .unwrap();
    let avro_path = avro_root.path().join(&avro_outputs[0].open_relative_path);
    let avro_session = open_format_session(
        &worker.connection,
        "avro.open.v1",
        "window-avro",
        "open-avro",
        local_source("source-grouped-avro", &avro_path),
        serde_json::json!({}),
        default_policy(),
    );

    let parquet_root = tempfile::tempdir().unwrap();
    let parquet_outputs = generate_parquet(
        &GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Parquet],
            format_options: FormatOptions::default(),
        },
        parquet_root.path(),
        &Observer,
    )
    .unwrap();
    let parquet_path = parquet_root
        .path()
        .join(&parquet_outputs[0].open_relative_path);
    let parquet_session = open_format_session(
        &worker.connection,
        "parquet.open.v1",
        "window-parquet",
        "open-parquet",
        local_source("source-grouped-parquet", &parquet_path),
        serde_json::json!({}),
        default_policy(),
    );

    let function_ids = worker
        .connection
        .operation_declarations()
        .map(|operation| operation.function_id.clone())
        .collect::<BTreeSet<_>>();
    for function in ["avro.open", "csv.open", "orc.open", "parquet.open"] {
        assert!(function_ids.contains(function));
    }
    let constrained = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 4,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let over_capacity = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-fifth", "open-fifth"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-grouped-fifth", &region_fixture())),
            output_authority: None,
        },
        constrained,
    );
    assert_failed_with(&over_capacity, "workerSessionLimit");

    worker.kill();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.connection.is_live() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    for (operation, session, request) in [
        (
            "orc.schema.v1",
            orc_session,
            br#"{"offset":0,"limit":1}"#.as_slice(),
        ),
        ("csv.contract.v1", csv_session, br#"{}"#.as_slice()),
        ("avro.header.v1", avro_session, br#"{}"#.as_slice()),
        ("parquet.schema.v1", parquet_session, br#"{}"#.as_slice()),
    ] {
        assert_eq!(
            worker
                .connection
                .project_retained(operation, session, request.to_vec())
                .unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    worker.stop();
}

struct ConnectedWorker {
    connection: WorkerConnection,
    abort: UnixStream,
    thread: Option<JoinHandle<Result<(), GrpcRuntimeError>>>,
}

struct Observer;

impl GenerationObserver for Observer {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }

    fn update(&self, _progress: WriterProgress) {}
}

impl ConnectedWorker {
    fn start() -> Self {
        Self::start_inner(None)
    }

    fn start_with_helper(helper: OrcRuntime) -> Self {
        Self::start_inner(Some(helper))
    }

    fn start_inner(helper: Option<OrcRuntime>) -> Self {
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
            feature = "format-avro"
        )))]
        let (catalog, adapter) = if let Some(helper) = helper {
            prisena_default_worker::orc_adapter_runtime_with_helper_for_tests(&platform, helper)
                .unwrap()
        } else {
            prisena_default_worker::orc_adapter_runtime_for_tests(&platform).unwrap()
        };
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro"
        ))]
        let (catalog, adapter) = if let Some(helper) = helper {
            prisena_default_worker::parquet_csv_avro_orc_adapter_runtime_with_helper_for_tests(
                &platform, helper,
            )
            .unwrap()
        } else {
            prisena_default_worker::parquet_csv_avro_orc_adapter_runtime_for_tests(&platform)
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
                operation_catalog: catalog,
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

fn submit_with_anonymous_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
    credential_generation: &str,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let readiness = wait_for_credential_request(connection, &job);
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
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap(),
        AckDisposition::Installed
    );
    connection.wait_for_terminal(&job).unwrap()
}

fn submit_with_unavailable_credentials(
    connection: &WorkerConnection,
    request: HostJobRequest,
    policy: FrozenHostJobPolicy,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    let prepared = connection.prepare_job_with_policy(request, policy).unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let readiness = wait_for_credential_request(connection, &job);
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: None,
                availability: CredentialAvailability::Unavailable as i32,
                material: None,
                unavailable_code: Some("locked".into()),
            })
            .unwrap(),
        AckDisposition::Unavailable
    );
    connection.wait_for_terminal(&job).unwrap()
}

fn wait_for_credential_request(
    connection: &WorkerConnection,
    job: &prisena_format_plugin_contract::grpc_wire::JobReference,
) -> prisena_format_plugin_contract::grpc_wire::CredentialRequest {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if let Some(readiness) = snapshot.credential_request {
            return readiness;
        }
        assert!(
            Instant::now() < deadline,
            "credential request did not arrive"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn open_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    policy: FrozenHostJobPolicy,
) -> String {
    open_session_with_request(
        connection,
        window_id,
        open_id,
        source,
        serde_json::json!({}),
        policy,
    )
}

fn open_session_with_request(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> String {
    open_format_session(
        connection,
        "orc.open.v1",
        window_id,
        open_id,
        source,
        request,
        policy,
    )
}

fn open_format_session(
    connection: &WorkerConnection,
    operation_key: &str,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    request: serde_json::Value,
    policy: FrozenHostJobPolicy,
) -> String {
    let terminal = submit(
        connection,
        HostJobRequest {
            operation_key: operation_key.into(),
            owner: owner(OwnerKind::Open, window_id, open_id),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        policy,
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    connection.fetch_result(reference.clone()).unwrap();
    connection.acknowledge_result(reference).unwrap();
    session_id
}

fn open_failure(
    connection: &WorkerConnection,
    identity: &str,
    path: &Path,
    request: serde_json::Value,
) -> prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot {
    submit(
        connection,
        HostJobRequest {
            operation_key: "orc.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-failure", identity),
            session_id: None,
            private_request: serde_json::to_vec(&request).unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source(&format!("source-{identity}"), path)),
            output_authority: None,
        },
        default_policy(),
    )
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
        .unwrap_or_else(|error| panic!("{operation_key} projection failed: {error:?}"));
    serde_json::from_slice(&bytes).unwrap()
}

fn claim_json(
    connection: &WorkerConnection,
    terminal: prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
) -> serde_json::Value {
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let result = connection.fetch_result(reference.clone()).unwrap();
    connection.acknowledge_result(reference).unwrap();
    serde_json::from_slice(&result.private_result).unwrap()
}

fn claim(
    connection: &WorkerConnection,
    terminal: prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
) {
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    connection.fetch_result(reference.clone()).unwrap();
    connection.acknowledge_result(reference).unwrap();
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

fn local_source(source_reference: &str, path: &Path) -> SourceAuthority {
    let canonical = path.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::StandaloneFile as i32,
            canonical_path: canonical.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn local_table_source(source_reference: &str, path: &Path) -> SourceAuthority {
    let canonical = path.canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::TableRoot as i32,
            canonical_path: canonical.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn remote_source(
    source_reference: &str,
    connection_revision: &str,
    server: &RemoteFixture,
) -> SourceAuthority {
    SourceAuthority {
        source_reference: Some(source_reference.into()),
        scope: Some(source_authority::Scope::Remote(Box::new(
            RemoteSourceAuthority {
                connection_id: Some("connection-remote".into()),
                connection_revision: Some(connection_revision.into()),
                credential_binding_id: Some("binding-remote".into()),
                mount_id: Some("mount-remote".into()),
                endpoint: Some(RemoteEndpoint {
                    kind: Some(remote_endpoint::Kind::Custom(CustomEndpoint {
                        base_url: Some(server.base_url()),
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
                bucket: Some("bucket".into()),
                authorized_prefix: Some(String::new()),
                selection_kind: RemoteSelectionKind::Object as i32,
                selected_key: Some("data.orc".into()),
            },
        ))),
    }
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
        function_id: Some("orc.generate".into()),
        operation_key: Some("orc.generate.v1".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(child_name.into()),
    }
}

fn region_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/default-worker/region-zlib-index-bloom.orc")
}

fn nation_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/default-worker/nation-zlib-index.orc")
}

fn uncompressed_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/default-worker/simple-none-index.orc")
}

struct FakeOrcResources {
    root: tempfile::TempDir,
    _state: tempfile::TempDir,
    _inheritable_sentinel: OwnedFd,
    marker: PathBuf,
}

impl FakeOrcResources {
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
        let writer = root.path().join("prisena-orc-writer");
        let script = format!(
            "#!/bin/sh\n\
             if [ -e '/dev/fd/{}' ]; then echo 'inherited descriptor' >&2; exit 19; fi\n\
             if [ \"$HOME\" != \"$TMPDIR\" ] || [ \"$PATH\" != '/nonexistent' ]; then exit 18; fi\n\
             IFS= read -r header || exit 20\n\
             printf '%s\\n' \"$3\" >> '{}'\n\
             if [ \"$3\" = \"lineitem\" ]; then while :; do :; done; fi\n\
             count=0\n\
             while IFS= read -r row; do count=$((count + 1)); done\n\
             case \"$3\" in\n\
               region) source='{}' ;;\n\
               nation) source='{}' ;;\n\
               *) echo 'forced helper failure' >&2; exit 9 ;;\n\
             esac\n\
             /bin/cp \"$source\" \"$2\" || exit 10\n\
             printf '{{\"rowsWritten\":%s}}\\n' \"$count\"\n",
            sentinel_fd,
            shell_path(&marker),
            shell_path(&region_fixture()),
            shell_path(&nation_fixture()),
        );
        fs::write(&writer, script).unwrap();
        let mut permissions = fs::metadata(&writer).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&writer, permissions).unwrap();
        fs::write(root.path().join("sources.lock.json"), b"{}\n").unwrap();
        fs::write(
            root.path().join("THIRD_PARTY_NOTICES.md"),
            b"test-only notices\n",
        )
        .unwrap();
        fs::create_dir(root.path().join("licenses")).unwrap();
        fs::write(root.path().join("licenses/LICENSE.txt"), b"test license\n").unwrap();
        let files = [
            "prisena-orc-writer",
            "sources.lock.json",
            "THIRD_PARTY_NOTICES.md",
            "licenses/LICENSE.txt",
        ]
        .into_iter()
        .map(|relative| {
            (
                relative.to_owned(),
                sha256_file(&root.path().join(relative)),
            )
        })
        .collect::<BTreeMap<_, _>>();
        fs::write(
            root.path().join("manifest.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "version": 1,
                "protocolVersion": 2,
                "orcVersion": "2.3.1",
                "architecture": resource_architecture(),
                "inputFingerprint": "a".repeat(64),
                "files": files,
                "directories": ["licenses"]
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

    fn writer(&self) -> PathBuf {
        self.root.path().join("prisena-orc-writer")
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

struct RemoteFixture {
    address: std::net::SocketAddr,
    state: Arc<Mutex<RemoteObject>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct RemoteObject {
    bytes: Vec<u8>,
    revision: u64,
}

impl RemoteFixture {
    fn new(bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(RemoteObject { bytes, revision: 1 }));
        let stop = Arc::new(AtomicBool::new(false));
        let server_state = Arc::clone(&state);
        let server_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let request_state = Arc::clone(&server_state);
                        std::thread::spawn(move || serve_remote_request(stream, &request_state));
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
            state,
            stop,
            thread: Some(thread),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn advance_revision(&self, bytes: Vec<u8>) {
        let mut state = self.state.lock().unwrap();
        state.bytes = bytes;
        state.revision += 1;
    }
}

impl Drop for RemoteFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

fn serve_remote_request(mut stream: TcpStream, state: &Arc<Mutex<RemoteObject>>) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.set_nodelay(true).unwrap();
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
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    if !matches!(method, "HEAD" | "GET") || path != "/bucket/data.orc" {
        write_http_response(&mut stream, 404, &[], None, 1, None);
        return;
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect::<BTreeMap<_, _>>();
    let state = state.lock().unwrap();
    let etag = format!("\"revision-{}\"", state.revision);
    if headers
        .get("if-match")
        .is_some_and(|expected| expected != &etag)
    {
        write_http_response(&mut stream, 412, &[], None, state.revision, None);
        return;
    }
    if method == "HEAD" {
        write_http_response(
            &mut stream,
            200,
            &[],
            Some(state.bytes.len()),
            state.revision,
            None,
        );
        return;
    }
    let Some(range) = headers.get("range") else {
        write_http_response(
            &mut stream,
            200,
            &state.bytes,
            Some(state.bytes.len()),
            state.revision,
            None,
        );
        return;
    };
    let Some((start, end)) = parse_http_range(range, state.bytes.len()) else {
        write_http_response(&mut stream, 416, &[], None, state.revision, None);
        return;
    };
    let content_range = format!("bytes {start}-{end}/{}", state.bytes.len());
    write_http_response(
        &mut stream,
        206,
        &state.bytes[start..=end],
        Some(state.bytes.len()),
        state.revision,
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

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    body: &[u8],
    object_len: Option<usize>,
    revision: u64,
    content_range: Option<&str>,
) {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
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
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {content_length}\r\nETag: \"revision-{revision}\"\r\nLast-Modified: Wed, 17 Sep 2025 12:00:00 GMT\r\nx-amz-version-id: version-{revision}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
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
