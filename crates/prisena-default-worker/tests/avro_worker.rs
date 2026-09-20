#![cfg(feature = "format-avro")]

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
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
use prisena_generator::{
    AvroCodec, FormatOptions, GenerationError, GenerationObserver, GenerationSpec, OutputFormat,
    ScaleFactor, TpchTable, WriterProgress, generate_avro,
};

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-avro-test-1";

#[test]
fn public_worker_runs_the_complete_local_avro_session() {
    let worker = ConnectedWorker::start();
    let fixture = AvroFixture::new(TpchTable::Region, AvroCodec::Zstandard, 1);
    let source = local_source("source-local-complete", &fixture.path);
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
            operation_key: "avro.open.v1".into(),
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
    assert_eq!(opened["schemaVersion"], "prisena-avro-open-result-v1");
    assert_eq!(opened["overview"]["objectCount"], 5);
    assert_eq!(opened["overview"]["codec"], "zstandard");
    assert!(opened["overview"]["sourceBytes"].as_u64().unwrap() > 0);
    assert!(opened["overview"]["headerBytes"].as_u64().unwrap() > 0);
    assert!(opened["overview"]["blockCount"].as_u64().unwrap() > 0);
    assert_eq!(opened["structureCoverage"]["complete"], true);
    assert_eq!(opened["structureCoverage"]["objects"], 5);
    assert_eq!(opened["retainedAccount"]["scope"], "workerSession");
    assert_eq!(
        worker.connection.acknowledge_result(reference).unwrap(),
        AckDisposition::Claimed
    );

    let header = project(
        &worker.connection,
        "avro.header.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(header["overview"]["objectCount"], 5);
    assert!(
        header["writerSchemaJson"]
            .as_str()
            .unwrap()
            .contains("r_regionkey")
    );
    assert_eq!(header["retainedAccount"]["scope"], "workerSession");

    let schema = project(
        &worker.connection,
        "avro.schema.v1",
        &session_id,
        serde_json::json!({"offset": 0, "limit": 10_000}),
    );
    assert!(schema["total"].as_u64().unwrap() >= 4);
    assert!(!schema["items"].as_array().unwrap().is_empty());
    assert!(
        schema["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["pointer"] == "$/fields/0")
    );

    let blocks = project(
        &worker.connection,
        "avro.blocks.v1",
        &session_id,
        serde_json::json!({"offset": 0, "limit": 10_000}),
    );
    assert!(blocks["total"].as_u64().unwrap() > 0);
    assert!(blocks["items"][0]["storedBytes"].as_u64().unwrap() > 0);
    assert_eq!(blocks["items"][0]["objectCount"], 5);

    let quick_look = project(
        &worker.connection,
        "avro.quick-look.v1",
        &session_id,
        serde_json::json!({"subject": {"kind": "target"}, "detail": "folded"}),
    );
    assert_eq!(quick_look["coverage"]["kind"], "complete");
    assert!(!quick_look["cells"].as_array().unwrap().is_empty());

    let preview = submit_session_job(
        &worker.connection,
        "avro.preview.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"offset": 1, "limit": 3}),
        policy,
    );
    assert_succeeded(&preview);
    let preview_reference = preview.result.unwrap();
    let preview_result = worker
        .connection
        .fetch_result(preview_reference.clone())
        .unwrap();
    let preview: serde_json::Value =
        serde_json::from_slice(&preview_result.private_result).unwrap();
    assert_eq!(preview["totalRows"], 5);
    assert_eq!(preview["rows"].as_array().unwrap().len(), 3);
    assert_eq!(preview["columns"][0]["name"], "r_regionkey");
    worker
        .connection
        .acknowledge_result(preview_reference)
        .unwrap();

    let detail = submit_session_job(
        &worker.connection,
        "avro.block-detail.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({"blockOrdinal": 0}),
        policy,
    );
    assert_succeeded(&detail);
    let detail_reference = detail.result.unwrap();
    let detail_result = worker
        .connection
        .fetch_result(detail_reference.clone())
        .unwrap();
    let detail: serde_json::Value = serde_json::from_slice(&detail_result.private_result).unwrap();
    assert_eq!(
        detail["block"]["blockReference"],
        blocks["items"][0]["blockReference"]
    );
    assert!(detail["sampledBytes"].as_u64().unwrap() > 0);
    assert!(detail["sampledBytes"].as_u64().unwrap() <= 64);
    assert!(!detail["storedSampleBase64"].as_str().unwrap().is_empty());
    worker
        .connection
        .acknowledge_result(detail_reference)
        .unwrap();

    let query = submit_session_job(
        &worker.connection,
        "avro.query.v1",
        "window-local",
        &session_id,
        &source,
        serde_json::json!({
            "sql": "select r_regionkey, r_name from data order by r_regionkey"
        }),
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
    assert_eq!(
        query_result["targetRevision"],
        opened["overview"]["sourceRevision"]
    );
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

    let all_operation_keys = worker
        .connection
        .operation_declarations()
        .map(|operation| operation.operation_key.clone())
        .collect::<BTreeSet<_>>();
    assert!(
        all_operation_keys
            .iter()
            .all(|key| !key.starts_with("orc.") && !key.starts_with("hudi."))
    );
    let operation_keys = all_operation_keys
        .into_iter()
        .filter(|key| key.starts_with("avro."))
        .collect::<BTreeSet<_>>();
    let expected = [
        "avro.block-detail.v1",
        "avro.blocks.v1",
        "avro.generate.v1",
        "avro.header.v1",
        "avro.open.v1",
        "avro.preview.v1",
        "avro.query.v1",
        "avro.quick-look.v1",
        "avro.recognize.v1",
        "avro.schema.v1",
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
            .project_retained("avro.header.v1", session_id, br#"{}"#.to_vec())
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
fn public_worker_keeps_avro_windows_independent_and_rejects_revision_drift() {
    let worker = ConnectedWorker::start();
    let first = AvroFixture::new(TpchTable::Region, AvroCodec::Null, 16);
    let second = AvroFixture::new(TpchTable::Nation, AvroCodec::Deflate, 16);
    let first_source = local_source("source-window-a", &first.path);
    let second_source = local_source("source-window-b", &second.path);
    let policy = default_policy();
    let first_session = open_session(
        &worker.connection,
        "window-a",
        "open-a",
        first_source.clone(),
        policy,
    );
    let second_session = open_session(
        &worker.connection,
        "window-b",
        "open-b",
        second_source.clone(),
        policy,
    );

    fs::copy(&second.path, &first.path).unwrap();
    let drifted = submit_session_job(
        &worker.connection,
        "avro.preview.v1",
        "window-a",
        &first_session,
        &first_source,
        serde_json::json!({"offset": 0, "limit": 1}),
        policy,
    );
    assert_failed_with(&drifted, "sourceChanged");

    let latest_session = open_session(
        &worker.connection,
        "window-a",
        "open-a-latest",
        local_source("source-window-a-latest", &first.path),
        policy,
    );
    let latest_schema = project(
        &worker.connection,
        "avro.schema.v1",
        &latest_session,
        serde_json::json!({"offset": 0, "limit": 50}),
    );
    assert!(!latest_schema["items"].as_array().unwrap().is_empty());
    let latest_header = project(
        &worker.connection,
        "avro.header.v1",
        &latest_session,
        serde_json::json!({}),
    );
    assert!(
        latest_header["writerSchemaJson"]
            .as_str()
            .unwrap()
            .contains("n_nationkey")
    );

    let unaffected = submit_session_job(
        &worker.connection,
        "avro.preview.v1",
        "window-b",
        &second_session,
        &second_source,
        serde_json::json!({"offset": 0, "limit": 1}),
        policy,
    );
    assert_succeeded(&unaffected);
    claim(&worker.connection, unaffected);
    assert_eq!(
        worker
            .connection
            .release_owner(owner(OwnerKind::Process, "window-a", "window-a-process"))
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        project(
            &worker.connection,
            "avro.header.v1",
            &second_session,
            serde_json::json!({}),
        )["overview"]["objectCount"],
        25
    );
    worker.stop();
}

#[test]
fn public_worker_opens_only_delegated_avro_table_members() {
    let worker = ConnectedWorker::start();
    let fixture = AvroFixture::new(TpchTable::Region, AvroCodec::Snappy, 16);
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("data")).unwrap();
    fs::copy(&fixture.path, root.path().join("data/part.avro")).unwrap();
    let source = local_table_source("source-table-child", root.path());
    let session = open_session_with_request(
        &worker.connection,
        "window-table-child",
        "open-table-child",
        source,
        serde_json::json!({"tableMember": "data/part.avro"}),
        default_policy(),
    );
    assert_eq!(
        project(
            &worker.connection,
            "avro.header.v1",
            &session,
            serde_json::json!({}),
        )["overview"]["objectCount"],
        5
    );

    let escaped = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-table-child", "open-escape"),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "../outside.avro"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_table_source("source-table-escape", root.path())),
            output_authority: None,
        },
        default_policy(),
    );
    assert_failed_with(&escaped, "invalidSource");
    worker.stop();
}

#[test]
fn public_worker_rejects_malformed_and_out_of_budget_avro_without_publication() {
    let worker = ConnectedWorker::start();
    let malformed = RawFixture::new("malformed.avro", b"not an Avro object container file");
    let malformed_open = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-malformed", "open-malformed"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-malformed", &malformed.path)),
            output_authority: None,
        },
        default_policy(),
    );
    assert_failed_with(&malformed_open, "avroCaptureFailed");
    assert!(
        malformed_open
            .result
            .as_ref()
            .and_then(|result| result.published_session.as_ref())
            .is_none()
    );

    let fixture = AvroFixture::new(TpchTable::Region, AvroCodec::Zstandard, 1);
    let mut budget = serde_json::to_value(prisena_model::OpenBudgetPolicy::default().avro).unwrap();
    budget["storedBlockBytes"] = serde_json::json!(1);
    let bounded = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-bounded", "open-bounded"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({"openBudget": budget}))
                .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-bounded", &fixture.path)),
            output_authority: None,
        },
        default_policy(),
    );
    assert_failed_with(&bounded, "avroCaptureFailed");

    let invalid_budget = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-bounded", "open-invalid-budget"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "openBudget": {
                    "subjectRetainedBytes": 0,
                    "headerBytes": 1,
                    "metadataEntries": 1,
                    "schemaNodes": 1,
                    "blocks": 1,
                    "storedBlockBytes": 1,
                    "decompressedBlockBytes": 1
                }
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-invalid-budget", &fixture.path)),
            output_authority: None,
        },
        default_policy(),
    );
    assert_failed_with(&invalid_budget, "invalidOpenBudget");
    worker.stop();
}

#[test]
fn public_worker_uses_fresh_remote_credentials_and_rejects_revision_drift() {
    let worker = ConnectedWorker::start();
    let region = AvroFixture::new(TpchTable::Region, AvroCodec::Snappy, 16);
    let nation = AvroFixture::new(TpchTable::Nation, AvroCodec::Deflate, 16);
    let remote = RemoteFixture::new(region.bytes());
    let source = remote_source("source-remote", "connection-revision-remote", &remote);
    let policy = default_policy();
    let opened = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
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
    assert_succeeded_for(&opened, "remote open");
    let reference = opened.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let result = worker.connection.fetch_result(reference.clone()).unwrap();
    let result: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(result["overview"]["objectCount"], 5);
    let first_revision = result["overview"]["sourceRevision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(first_revision.starts_with("version-"));
    worker.connection.acknowledge_result(reference).unwrap();

    let unavailable = submit_with_unavailable_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(&serde_json::json!({"offset": 0, "limit": 1}))
                .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
    );
    assert_failed_with(&unavailable, "credentialUnavailable");

    let preview = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id.clone()),
            private_request: serde_json::to_vec(&serde_json::json!({"offset": 0, "limit": 1}))
                .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-preview",
    );
    assert_succeeded_for(&preview, "remote preview");
    claim(&worker.connection, preview);

    let query = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.query.v1".into(),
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
    assert_succeeded_for(&query, "remote query");
    claim(&worker.connection, query);

    remote.advance_revision(nation.bytes());
    let drifted = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote", &session_id),
            session_id: Some(session_id),
            private_request: serde_json::to_vec(&serde_json::json!({"offset": 0, "limit": 1}))
                .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-remote".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-drift",
    );
    assert_failed_with(&drifted, "sourceChanged");

    let latest = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-latest"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_source(
                "source-remote-latest",
                "connection-revision-remote",
                &remote,
            )),
            output_authority: None,
        },
        policy,
        "credential-generation-latest",
    );
    assert_succeeded_for(&latest, "remote latest open");
    let latest_reference = latest.result.unwrap();
    let latest_result = worker
        .connection
        .fetch_result(latest_reference.clone())
        .unwrap();
    let latest_result: serde_json::Value =
        serde_json::from_slice(&latest_result.private_result).unwrap();
    assert_ne!(latest_result["overview"]["sourceRevision"], first_revision);
    worker
        .connection
        .acknowledge_result(latest_reference)
        .unwrap();

    let table_open = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-table"),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "data/part.avro"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_table_source(
                "source-remote-table",
                "connection-revision-remote",
                &remote,
            )),
            output_authority: None,
        },
        policy,
        "credential-generation-table",
    );
    assert_succeeded_for(&table_open, "remote table child open");
    claim(&worker.connection, table_open);

    let table_escape = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-table-escape"),
            session_id: None,
            private_request: serde_json::to_vec(
                &serde_json::json!({"tableMember": "../outside.avro"}),
            )
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_table_source(
                "source-remote-table-escape",
                "connection-revision-remote",
                &remote,
            )),
            output_authority: None,
        },
        policy,
        "credential-generation-table-escape",
    );
    assert_failed_with(&table_escape, "invalidSource");
    worker.stop();
}

#[test]
fn public_worker_rejects_a_remote_revision_change_after_the_data_read() {
    let worker = ConnectedWorker::start();
    let region = AvroFixture::new(TpchTable::Region, AvroCodec::Null, 16);
    let nation = AvroFixture::new(TpchTable::Nation, AvroCodec::Null, 16);
    let remote = RemoteFixture::new(region.bytes());
    let source = remote_source("source-remote-final", "connection-revision-final", &remote);
    let policy = default_policy();
    let opened = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote-final", "open-remote-final"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        policy,
        "credential-generation-final-open",
    );
    assert_succeeded_for(&opened, "remote final-check open");
    let reference = opened.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    worker.connection.acknowledge_result(reference).unwrap();

    remote.advance_after_next_get(nation.bytes());
    let preview = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.preview.v1".into(),
            owner: owner(OwnerKind::Session, "window-remote-final", &session_id),
            session_id: Some(session_id),
            private_request: serde_json::to_vec(&serde_json::json!({"offset": 0, "limit": 5}))
                .unwrap(),
            source_reference: source.source_reference.clone(),
            connection_revision: Some("connection-revision-final".into()),
            source_authority: None,
            output_authority: None,
        },
        policy,
        "credential-generation-final-preview",
    );
    assert_failed_with(&preview, "sourceChanged");
    worker.stop();
}

#[test]
fn public_worker_generates_every_avro_codec_and_block_control_without_replacing_output() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    for (index, (block_kib, codec)) in [
        (1, "null"),
        (16, "deflate"),
        (64, "snappy"),
        (1024, "zstandard"),
    ]
    .into_iter()
    .enumerate()
    {
        let generation_id = format!("generation-avro-{index}");
        let directory_name = format!("tpch-avro-{index}");
        let request = serde_json::json!({
            "scaleFactor": "0.001",
            "tables": ["region"],
            "formats": ["avro"],
            "formatOptions": {
                "avro": {"blockKiB": block_kib, "codec": codec}
            }
        });
        let terminal = submit(
            &worker.connection,
            HostJobRequest {
                operation_key: "avro.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", &generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&request).unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    &generation_id,
                    &directory_name,
                    "window-generation",
                )),
            },
            default_policy(),
        );
        assert_succeeded_for(
            &terminal,
            &format!("generation codec={codec} blockKiB={block_kib}"),
        );
        assert_eq!(
            GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::Published
        );
        let reference = terminal.result.unwrap();
        let result = worker.connection.fetch_result(reference.clone()).unwrap();
        let envelope = result.generation_result.unwrap();
        assert_eq!(envelope.outputs.len(), 1);
        assert_eq!(envelope.outputs[0].row_count, 5);
        let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
        assert_eq!(private["formatOptions"]["blockKiB"], block_kib);
        assert_eq!(private["formatOptions"]["codec"], codec);
        assert_eq!(private["readback"], "checkedVendoredReader");
        worker.connection.acknowledge_result(reference).unwrap();

        let published = parent.path().join(&directory_name).join("avro/region.avro");
        assert!(published.is_file());
        let generated_source = local_source(&format!("source-generated-{index}"), &published);
        let generated_session = open_session(
            &worker.connection,
            "window-generation",
            &format!("open-generated-{index}"),
            generated_source.clone(),
            default_policy(),
        );
        assert_eq!(
            project(
                &worker.connection,
                "avro.header.v1",
                &generated_session,
                serde_json::json!({}),
            )["overview"]["codec"],
            codec
        );
        let readback = submit_session_job(
            &worker.connection,
            "avro.preview.v1",
            "window-generation",
            &generated_session,
            &generated_source,
            serde_json::json!({"offset": 0, "limit": 5}),
            default_policy(),
        );
        assert_succeeded(&readback);
        claim(&worker.connection, readback);
    }

    let collision_id = "generation-avro-collision";
    let collision = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "avro.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", collision_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "0.001",
                    "tables": ["region"],
                    "formats": ["avro"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    collision_id,
                    "tpch-avro-0",
                    "window-generation",
                )),
            },
            default_policy(),
        )
        .unwrap();
    assert_eq!(
        worker.connection.submit_prepared(&collision).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    assert!(parent.path().read_dir().unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".prisena-generating-")
    }));

    let invalid_id = "generation-avro-invalid";
    let invalid = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.generate.v1".into(),
            owner: owner(OwnerKind::Generation, "window-generation", invalid_id),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({
                "scaleFactor": "0.001",
                "tables": ["region"],
                "formats": ["avro"],
                "formatOptions": {"avro": {"blockKiB": 0, "codec": "null"}}
            }))
            .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: None,
            output_authority: Some(output_authority(
                parent.path(),
                invalid_id,
                "tpch-avro-invalid",
                "window-generation",
            )),
        },
        default_policy(),
    );
    assert_failed_with(&invalid, "invalidGenerationRequest");
    assert!(!parent.path().join("tpch-avro-invalid").exists());
    worker.stop();
}

#[test]
fn public_worker_cancels_avro_generation_and_expires_unclaimed_sessions() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-avro-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "avro.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-cancel", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["avro"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    generation_id,
                    "tpch-canceled",
                    "window-cancel",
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
    assert!(!parent.path().join("tpch-canceled").exists());

    let fixture = AvroFixture::new(TpchTable::Region, AvroCodec::Null, 16);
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
                operation_key: "avro.open.v1".into(),
                owner: owner(OwnerKind::Open, "window-expiry", "open-expiry"),
                session_id: None,
                private_request: br#"{}"#.to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source("source-expiry", &fixture.path)),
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
            "avro.header.v1",
            session_id.clone(),
            br#"{}"#.to_vec(),
        ) {
            Err(WorkerConnectionError::NotFound) => break,
            Ok(_) if Instant::now() < release_deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            outcome => panic!("expired Avro Session was not released: {outcome:?}"),
        }
    }
    worker.stop();
}

#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "generate-parquet"
))]
#[test]
fn grouped_parquet_csv_avro_catalog_shares_admission_and_epoch_loss() {
    use prisena_generator::generate_parquet;

    let mut worker = ConnectedWorker::start();
    let avro = AvroFixture::new(TpchTable::Region, AvroCodec::Null, 16);
    let avro_session = open_session(
        &worker.connection,
        "window-avro",
        "open-avro",
        local_source("source-grouped-avro", &avro.path),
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

    let parquet_root = tempfile::tempdir().unwrap();
    let outputs = generate_parquet(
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
    let parquet_path = parquet_root.path().join(&outputs[0].open_relative_path);
    let parquet_session = open_format_session(
        &worker.connection,
        "parquet.open.v1",
        "window-parquet",
        "open-parquet",
        local_source("source-grouped-parquet", &parquet_path),
        serde_json::json!({}),
        default_policy(),
    );

    assert_eq!(
        project(
            &worker.connection,
            "avro.header.v1",
            &avro_session,
            serde_json::json!({}),
        )["overview"]["objectCount"],
        5
    );
    assert_eq!(
        project(
            &worker.connection,
            "csv.contract.v1",
            &csv_session,
            serde_json::json!({}),
        )["status"],
        "available"
    );
    assert_eq!(
        project(
            &worker.connection,
            "parquet.schema.v1",
            &parquet_session,
            serde_json::json!({}),
        )["status"],
        "available"
    );
    let function_ids = worker
        .connection
        .operation_declarations()
        .map(|operation| operation.function_id.clone())
        .collect::<BTreeSet<_>>();
    assert!(function_ids.contains("avro.open"));
    assert!(function_ids.contains("csv.open"));
    assert!(function_ids.contains("parquet.open"));

    let constrained_policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 3,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let fourth = AvroFixture::new(TpchTable::Nation, AvroCodec::Null, 16);
    let over_capacity = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "avro.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-fourth", "open-fourth"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source("source-grouped-fourth", &fourth.path)),
            output_authority: None,
        },
        constrained_policy,
    );
    assert_failed_with(&over_capacity, "workerSessionLimit");

    worker.kill();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.connection.is_live() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!worker.connection.is_live());
    for (operation, session) in [
        ("avro.header.v1", avro_session),
        ("csv.contract.v1", csv_session),
        ("parquet.schema.v1", parquet_session),
    ] {
        assert_eq!(
            worker
                .connection
                .project_retained(operation, session, br#"{}"#.to_vec())
                .unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    worker.stop();
}

struct Observer;

impl GenerationObserver for Observer {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        Ok(())
    }

    fn update(&self, _progress: WriterProgress) {}
}

struct AvroFixture {
    _directory: tempfile::TempDir,
    path: std::path::PathBuf,
}

impl AvroFixture {
    fn new(table: TpchTable, codec: AvroCodec, block_kib: u32) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut options = FormatOptions::default();
        options.avro.codec = codec;
        options.avro.block_kib = block_kib;
        let outputs = generate_avro(
            &GenerationSpec {
                scale_factor: ScaleFactor::Tiny,
                tables: vec![table],
                formats: vec![OutputFormat::Avro],
                format_options: options,
            },
            directory.path(),
            &Observer,
        )
        .unwrap();
        let path = directory.path().join(&outputs[0].open_relative_path);
        Self {
            _directory: directory,
            path,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        fs::read(&self.path).unwrap()
    }
}

struct RawFixture {
    _directory: tempfile::TempDir,
    path: std::path::PathBuf,
}

impl RawFixture {
    fn new(name: &str, bytes: &[u8]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(name);
        fs::write(&path, bytes).unwrap();
        Self {
            _directory: directory,
            path,
        }
    }
}

struct ConnectedWorker {
    connection: WorkerConnection,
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
        #[cfg(all(feature = "format-parquet", feature = "format-csv"))]
        let (catalog, adapter) =
            prisena_default_worker::parquet_csv_avro_adapter_runtime_for_tests(&platform).unwrap();
        #[cfg(not(all(feature = "format-parquet", feature = "format-csv")))]
        let (catalog, adapter) =
            prisena_default_worker::avro_adapter_runtime_for_tests(&platform).unwrap();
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
        "avro.open.v1",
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

fn claim(
    connection: &WorkerConnection,
    terminal: prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
) {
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

fn assert_succeeded_for(
    terminal: &prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
    stage: &str,
) {
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded,
        "{stage}: {:?}",
        terminal.failure
    );
}

fn assert_failed_with(
    terminal: &prisena_format_plugin_contract::grpc_wire::SubmissionSnapshot,
    code: &str,
) {
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Failed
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

fn local_source(source_reference: &str, path: &std::path::Path) -> SourceAuthority {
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

fn local_table_source(source_reference: &str, path: &std::path::Path) -> SourceAuthority {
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
                selected_key: Some("data.avro".into()),
            },
        ))),
    }
}

fn remote_table_source(
    source_reference: &str,
    connection_revision: &str,
    server: &RemoteFixture,
) -> SourceAuthority {
    let mut source = remote_source(source_reference, connection_revision, server);
    let Some(source_authority::Scope::Remote(remote)) = source.scope.as_mut() else {
        unreachable!("remote_source always creates remote authority")
    };
    remote.selection_kind = RemoteSelectionKind::Table as i32;
    remote.selected_key = Some("table".into());
    source
}

fn output_authority(
    parent: &std::path::Path,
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
        function_id: Some("avro.generate".into()),
        operation_key: Some("avro.generate.v1".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(child_name.into()),
    }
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
    advance_after_get: Option<Vec<u8>>,
}

impl RemoteFixture {
    fn new(bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(RemoteObject {
            bytes,
            revision: 1,
            advance_after_get: None,
        }));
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

    fn advance_after_next_get(&self, bytes: Vec<u8>) {
        self.state.lock().unwrap().advance_after_get = Some(bytes);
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
    if !matches!(method, "HEAD" | "GET")
        || !matches!(path, "/bucket/data.avro" | "/bucket/table/data/part.avro")
    {
        write_http_response(&mut stream, 404, &[], None, 1);
        return;
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut state = state.lock().unwrap();
    let etag = format!("\"revision-{}\"", state.revision);
    if headers
        .get("if-match")
        .is_some_and(|expected| expected != &etag)
    {
        write_http_response(&mut stream, 412, &[], None, state.revision);
        return;
    }
    if method == "HEAD" {
        write_http_response(
            &mut stream,
            200,
            &[],
            Some(state.bytes.len()),
            state.revision,
        );
        return;
    }
    let Some(range) = headers.get("range") else {
        let payload = state.bytes.clone();
        let object_len = payload.len();
        let revision = state.revision;
        if let Some(next) = state.advance_after_get.take() {
            state.bytes = next;
            state.revision += 1;
        }
        drop(state);
        write_http_response(&mut stream, 200, &payload, Some(object_len), revision);
        return;
    };
    let Some((start, end)) = parse_http_range(range, state.bytes.len()) else {
        write_http_response(&mut stream, 416, &[], None, state.revision);
        return;
    };
    let object_len = state.bytes.len();
    let payload = state.bytes[start..=end].to_vec();
    let revision = state.revision;
    let content_range = format!("bytes {start}-{end}/{object_len}");
    if let Some(next) = state.advance_after_get.take() {
        state.bytes = next;
        state.revision += 1;
    }
    drop(state);
    write_http_response_with_range(
        &mut stream,
        206,
        &payload,
        Some(object_len),
        revision,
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
) {
    write_http_response_with_range(stream, status, body, object_len, revision, None);
}

fn write_http_response_with_range(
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
