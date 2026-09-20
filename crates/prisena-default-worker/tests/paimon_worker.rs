#![cfg(feature = "format-paimon")]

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

const WORKER_GROUP: &str = "prisena.default-worker.v1";
const PROCESS_EPOCH: &str = "epoch-paimon-test-1";

#[test]
fn public_worker_publishes_the_exact_paimon_catalog_and_local_revision() {
    let worker = ConnectedWorker::start();
    let paimon_operations = worker
        .catalog
        .operations
        .iter()
        .filter(|operation| operation.operation_key.starts_with("paimon."))
        .collect::<Vec<_>>();
    assert_eq!(paimon_operations.len(), 22);
    assert_eq!(
        paimon_operations
            .iter()
            .map(|operation| operation.function_id.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        22
    );
    assert!(paimon_operations.iter().all(|operation| {
        operation.function_id.starts_with("paimon.")
            && operation.request_schema_sha256.0.len() == 64
            && operation.response_schema_sha256.0.len() == 64
    }));

    let fixture = fixture("append_only");
    let source = local_table_source("source-paimon-local", &fixture);
    let (session_id, opened) = open_session(
        &worker.connection,
        "window-local",
        "open-local",
        source.clone(),
        default_policy(),
    );
    assert_eq!(opened["schemaVersion"], "prisena-paimon-open-result-v1");
    assert_eq!(opened["overview"]["sourceName"], "append_only");
    assert_eq!(opened["overview"]["snapshotId"], 2);
    assert_eq!(opened["overview"]["totalRecordCount"], 5);
    assert_eq!(opened["currentRevision"]["accountSchemaVersion"], 2);
    assert_eq!(opened["childStructure"]["complete"], true);
    assert!(opened["childStructure"]["parquet"].as_u64().unwrap() >= 1);
    assert!(
        opened["retainedAccount"]["retained"]["retainedBytes"]
            .as_u64()
            .unwrap()
            > 0
    );

    let snapshot = project(
        &worker.connection,
        "paimon.snapshot.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(
        snapshot["overview"]["sourceRevision"],
        opened["overview"]["sourceRevision"]
    );
    assert_eq!(snapshot["retainedAccount"]["scope"], "workerSession");
    let schema = project(
        &worker.connection,
        "paimon.schema.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(schema["overview"]["schemaId"], 0);
    let occurrences = project(
        &worker.connection,
        "paimon.manifests.v1",
        &session_id,
        serde_json::json!({"view": "occurrences", "offset": 0, "limit": 10_000}),
    );
    assert_eq!(occurrences["status"], "available");
    assert!(occurrences["total"].as_u64().unwrap() >= 1);
    let artifacts = project(
        &worker.connection,
        "paimon.manifests.v1",
        &session_id,
        serde_json::json!({"view": "artifacts", "offset": 0, "limit": 10_000}),
    );
    assert_eq!(artifacts["status"], "available");
    assert!(artifacts["total"].as_u64().unwrap() >= 1);
    let membership = membership(&worker.connection, &session_id);
    assert_eq!(membership["status"], "available");
    assert!(membership["total"].as_u64().unwrap() >= 1);
    assert!(membership["items"].as_array().unwrap().iter().any(|item| {
        item["membership"] == "active"
            && item["fileFormat"] == "parquet"
            && item["fileReference"].is_string()
    }));
    let layout = project(
        &worker.connection,
        "paimon.layout.v1",
        &session_id,
        account_page("bucketCoordinates"),
    );
    assert_eq!(layout["status"], "available");
    assert!(layout["total"].as_u64().unwrap() >= 1);
    let quick_look = project(
        &worker.connection,
        "paimon.quick-look.v1",
        &session_id,
        serde_json::json!({"subject": {"kind": "target"}, "detail": "folded"}),
    );
    assert_eq!(quick_look["coverage"]["kind"], "complete");
    assert!(!quick_look["cells"].as_array().unwrap().is_empty());

    let preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.logical-preview.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({"scope": {"kind": "table"}, "offset": 0, "limit": 3}),
            default_policy(),
        ),
    );
    assert_eq!(preview["evidenceOrigin"], "native");
    assert_eq!(preview["rows"].as_array().unwrap().len(), 3);
    assert_eq!(preview["total"], 4);
    assert_eq!(preview["totalIsExact"], false);

    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.query.v1",
            "window-local",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT id, name FROM data ORDER BY id"}),
            policy_with_rows(2),
        ),
    );
    assert_eq!(query.common.engine.engine_id, "datafusion");
    assert_eq!(query.common.result_coverage.total_rows, 5);
    assert_eq!(query.common.result_coverage.retained_rows, 2);
    assert!(query.common.result_coverage.complete_execution);
    assert_eq!(
        query.private["targetRevision"],
        opened["overview"]["sourceRevision"]
    );
    assert_eq!(query.private["output"]["execution"]["totalRows"], 5);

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
            .project_retained("paimon.snapshot.v1", session_id, br#"{}"#.to_vec())
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    worker.stop();
}

#[test]
fn public_worker_keeps_paimon_merge_delete_and_schema_evolution_query_semantics() {
    let worker = ConnectedWorker::start();
    for (ordinal, (name, sql, expected_rows)) in [
        ("pk_mor", "SELECT id, name FROM data ORDER BY id", 3_u64),
        ("pk_dv", "SELECT id, name FROM data ORDER BY id", 3_u64),
        ("schema_evo", "SELECT id, age FROM data ORDER BY id", 3_u64),
    ]
    .into_iter()
    .enumerate()
    {
        let source = local_table_source(&format!("source-{name}"), &fixture(name));
        let (session_id, opened) = open_session(
            &worker.connection,
            "window-query-matrix",
            &format!("open-{ordinal}"),
            source.clone(),
            default_policy(),
        );
        let query = claim_query(
            &worker.connection,
            submit_session_job(
                &worker.connection,
                "paimon.query.v1",
                "window-query-matrix",
                &session_id,
                &source,
                serde_json::json!({"sql": sql}),
                default_policy(),
            ),
        );
        assert_eq!(
            query.common.result_coverage.total_rows, expected_rows,
            "{name}"
        );
        assert_eq!(
            query.private["targetRevision"], opened["overview"]["sourceRevision"],
            "{name}"
        );
        if name == "pk_dv" {
            let deletion_vectors = project(
                &worker.connection,
                "paimon.indexes.v1",
                &session_id,
                account_page("deletionVectors"),
            );
            assert_eq!(deletion_vectors["status"], "available");
            assert_eq!(
                opened["currentRevision"]["sections"]["deletionVectors"]["status"],
                "available"
            );
            let indexes = project(
                &worker.connection,
                "paimon.indexes.v1",
                &session_id,
                account_page("indexEntries"),
            );
            assert!(indexes["total"].as_u64().unwrap() >= 1);
        }
    }
    worker.stop();
}

#[test]
fn public_worker_routes_parquet_orc_and_avro_children_inside_the_parent_session() {
    let worker = ConnectedWorker::start();

    let parquet_source = local_table_source("source-child-parquet", &fixture("append_only"));
    let (parquet_session, _) = open_session(
        &worker.connection,
        "window-children",
        "open-child-parquet",
        parquet_source.clone(),
        default_policy(),
    );
    let parquet_reference =
        active_file_reference(&membership(&worker.connection, &parquet_session), "parquet");
    let parquet_schema = project(
        &worker.connection,
        "paimon.child.parquet.structure.v1",
        &parquet_session,
        serde_json::json!({"fileReference": parquet_reference, "view": {"kind": "schema"}}),
    );
    assert!(!parquet_schema["fields"].as_array().unwrap().is_empty());
    let row_groups = project(
        &worker.connection,
        "paimon.child.parquet.structure.v1",
        &parquet_session,
        serde_json::json!({
            "fileReference": parquet_reference,
            "view": {"kind": "rowGroups", "offset": 0, "limit": 100}
        }),
    );
    assert!(row_groups["total"].as_u64().unwrap() >= 1);
    let parquet_preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.child.parquet.preview.v1",
            "window-children",
            &parquet_session,
            &parquet_source,
            serde_json::json!({
                "fileReference": parquet_reference,
                "scope": {"kind": "file"},
                "offset": 0,
                "limit": 2
            }),
            default_policy(),
        ),
    );
    assert!(!parquet_preview["rows"].as_array().unwrap().is_empty());
    assert_eq!(parquet_preview["semantics"], "physicalFileRows");

    let orc_source = local_table_source("source-child-orc", &fixture("orc_append"));
    let (orc_session, _) = open_session(
        &worker.connection,
        "window-children",
        "open-child-orc",
        orc_source.clone(),
        default_policy(),
    );
    let orc_reference = active_file_reference(&membership(&worker.connection, &orc_session), "orc");
    let orc_overview = project(
        &worker.connection,
        "paimon.child.orc.structure.v1",
        &orc_session,
        serde_json::json!({"fileReference": orc_reference, "view": {"kind": "overview"}}),
    );
    assert!(orc_overview["rows"].as_u64().unwrap() >= 1);
    let orc_streams = project(
        &worker.connection,
        "paimon.child.orc.structure.v1",
        &orc_session,
        serde_json::json!({
            "fileReference": orc_reference,
            "view": {"kind": "streams", "stripeOrdinal": 0, "offset": 0, "limit": 100}
        }),
    );
    assert!(!orc_streams["items"].as_array().unwrap().is_empty());
    let orc_preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.child.orc.preview.v1",
            "window-children",
            &orc_session,
            &orc_source,
            serde_json::json!({"fileReference": orc_reference, "offset": 0, "limit": 2}),
            default_policy(),
        ),
    );
    assert!(!orc_preview["rows"].as_array().unwrap().is_empty());
    let stream = &orc_streams["items"][0];
    let stream_detail = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.child.orc.stream-introspect.v1",
            "window-children",
            &orc_session,
            &orc_source,
            serde_json::json!({
                "fileReference": orc_reference,
                "stripeOrdinal": stream["stripeOrdinal"],
                "streamOrdinal": stream["streamOrdinal"],
                "offset": 0,
                "limit": 100
            }),
            default_policy(),
        ),
    );
    assert!(stream_detail["sampledBytes"].as_u64().unwrap() >= 1);

    let avro_source = local_table_source("source-child-avro", &fixture("avro_append"));
    let (avro_session, _) = open_session(
        &worker.connection,
        "window-children",
        "open-child-avro",
        avro_source.clone(),
        default_policy(),
    );
    let avro_reference =
        active_file_reference(&membership(&worker.connection, &avro_session), "avro");
    let avro_header = project(
        &worker.connection,
        "paimon.child.avro.structure.v1",
        &avro_session,
        serde_json::json!({"fileReference": avro_reference, "view": {"kind": "header"}}),
    );
    assert!(
        avro_header["writerSchemaJson"]
            .as_str()
            .unwrap()
            .contains("id")
    );
    let avro_blocks = project(
        &worker.connection,
        "paimon.child.avro.structure.v1",
        &avro_session,
        serde_json::json!({
            "fileReference": avro_reference,
            "view": {"kind": "blocks", "offset": 0, "limit": 100}
        }),
    );
    assert!(avro_blocks["total"].as_u64().unwrap() >= 1);
    let avro_preview = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.child.avro.preview.v1",
            "window-children",
            &avro_session,
            &avro_source,
            serde_json::json!({"fileReference": avro_reference, "offset": 0, "limit": 2}),
            default_policy(),
        ),
    );
    assert!(!avro_preview["rows"].as_array().unwrap().is_empty());
    let block_detail = claim_json(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.child.avro.block-detail.v1",
            "window-children",
            &avro_session,
            &avro_source,
            serde_json::json!({"fileReference": avro_reference, "blockOrdinal": 0}),
            default_policy(),
        ),
    );
    assert!(block_detail["sampledBytes"].as_u64().unwrap() >= 1);

    let wrong_parent = worker
        .connection
        .project_retained(
            "paimon.child.avro.structure.v1",
            parquet_session,
            serde_json::to_vec(&serde_json::json!({
                "fileReference": avro_reference,
                "view": {"kind": "header"}
            }))
            .unwrap(),
        )
        .unwrap_err();
    assert_eq!(wrong_parent, WorkerConnectionError::FailedPrecondition);
    worker.stop();
}

#[test]
fn public_worker_generates_paimon_with_all_options_and_reopens_the_exact_output() {
    let worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-paimon-options";
    let directory_name = "tpch-paimon-options";
    let options = serde_json::json!({
        "targetFileMiB": 1,
        "parquetBufferMiB": 2,
        "bucketCount": 2,
        "compression": "gzip",
        "metadataStats": "counts"
    });
    let request = serde_json::json!({
        "scaleFactor": "0.001",
        "tables": ["region"],
        "formats": ["paimon"],
        "formatOptions": {"paimon": options}
    });
    let terminal = submit(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.generate.v1".into(),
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
    assert_eq!(envelope.outputs[0].format, "paimon");
    assert_eq!(envelope.outputs[0].row_count, 5);
    let private: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
    assert_eq!(
        private["schemaVersion"],
        "prisena-paimon-generation-result-v1"
    );
    assert_eq!(private["formatOptions"], options);
    assert_eq!(private["readback"][0]["observedRows"], 5);
    assert_eq!(private["readback"][0]["complete"], true);
    worker.connection.acknowledge_result(reference).unwrap();

    let generated = parent.path().join(directory_name).join("paimon/region");
    assert!(generated.join("snapshot/LATEST").is_file());
    let source = local_table_source("source-generated-paimon", &generated);
    let (session_id, opened) = open_session(
        &worker.connection,
        "window-generation",
        "open-generated-paimon",
        source.clone(),
        default_policy(),
    );
    assert_eq!(
        opened["overview"]["sourceRevision"],
        private["readback"][0]["targetRevision"]
    );
    let query = claim_query(
        &worker.connection,
        submit_session_job(
            &worker.connection,
            "paimon.query.v1",
            "window-generation",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT COUNT(*) AS rows FROM data"}),
            default_policy(),
        ),
    );
    assert_eq!(query.private["output"]["execution"]["rows"][0][0], "5");

    let collision_id = "generation-paimon-collision";
    let collision = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "paimon.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", collision_id),
                session_id: None,
                private_request: serde_json::to_vec(&request).unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    collision_id,
                    directory_name,
                )),
            },
            default_policy(),
        )
        .unwrap();
    assert_eq!(
        worker.connection.submit_prepared(&collision).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    worker.stop();
}

#[test]
fn remote_open_reports_manifest_budget_after_an_expected_missing_next_snapshot() {
    let worker = ConnectedWorker::start();
    let remote = RemoteTableFixture::new(&fixture("append_only"));
    let mut budget = prisena_model::OpenBudgetPolicy::default();
    budget.paimon.manifest_entries = 1;
    budget.validate().unwrap();
    let terminal = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-budget", "open-budget"),
            session_id: None,
            private_request: serde_json::to_vec(&serde_json::json!({ "openBudget": budget }))
                .unwrap(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(remote_table_source(
                "source-budget",
                "connection-revision-budget",
                &remote,
            )),
            output_authority: None,
        },
        default_policy(),
        "credential-generation-budget",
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
        Some("paimonManifestEntryLimitExceeded"),
    );
    worker.stop();
}

#[test]
fn public_worker_freezes_remote_paimon_closure_and_revalidates_fresh_credentials() {
    let worker = ConnectedWorker::start();
    let remote = RemoteTableFixture::new(&fixture("append_only"));
    let connection_revision = "connection-revision-paimon";
    let source = remote_table_source("source-remote-paimon", connection_revision, &remote);
    let terminal = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-generation-open",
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
    assert_eq!(opened["overview"]["sourcePath"], "s3://bucket/table");
    assert!(
        opened["retainedAccount"]["paimonRetained"]["positiveObjectRevisions"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert!(
        opened["retainedAccount"]["paimonRetained"]["closureMembers"]
            .as_u64()
            .unwrap()
            >= 1
    );
    worker.connection.acknowledge_result(reference).unwrap();

    let query = claim_query(
        &worker.connection,
        submit_remote_session_job(
            &worker.connection,
            "paimon.query.v1",
            "window-remote",
            &session_id,
            &source,
            connection_revision,
            serde_json::json!({"sql": "SELECT id, name FROM data ORDER BY id"}),
            default_policy(),
            "credential-generation-query",
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 5);

    let mut latest = fs::read(fixture("append_only").join("snapshot/LATEST")).unwrap();
    latest.push(b'\n');
    remote.replace("snapshot/LATEST", latest);
    let drifted = submit_remote_session_job(
        &worker.connection,
        "paimon.logical-preview.v1",
        "window-remote",
        &session_id,
        &source,
        connection_revision,
        serde_json::json!({"scope": {"kind": "table"}, "offset": 0, "limit": 1}),
        default_policy(),
        "credential-generation-drift",
    );
    assert_eq!(JobState::try_from(drifted.state).unwrap(), JobState::Failed);
    assert_eq!(
        drifted
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceChanged")
    );

    let latest_source =
        remote_table_source("source-remote-paimon-latest", connection_revision, &remote);
    let latest_terminal = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-remote", "open-remote-latest"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(latest_source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-generation-latest",
    );
    assert_succeeded(&latest_terminal);
    let latest_reference = latest_terminal.result.unwrap();
    let latest_session = latest_reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let latest_result = worker
        .connection
        .fetch_result(latest_reference.clone())
        .unwrap();
    let latest_opened: serde_json::Value =
        serde_json::from_slice(&latest_result.private_result).unwrap();
    assert_eq!(
        latest_opened["overview"]["sourceRevision"],
        opened["overview"]["sourceRevision"]
    );
    worker
        .connection
        .acknowledge_result(latest_reference)
        .unwrap();

    assert_eq!(
        worker
            .connection
            .revoke_connection_revision(connection_revision.into(), "revoke-paimon-1".into())
            .unwrap(),
        AckDisposition::Installed
    );
    let revoked = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "paimon.query.v1".into(),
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
fn public_worker_keeps_remote_structure_after_endpoint_stop_and_types_live_read_failure() {
    let worker = ConnectedWorker::start();
    let mut remote = RemoteTableFixture::new(&fixture("append_only"));
    let revision = "connection-revision-endpoint-stop";
    let source = remote_table_source("source-remote-endpoint-stop", revision, &remote);
    let terminal = submit_with_anonymous_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(
                OwnerKind::Open,
                "window-endpoint-stop",
                "open-endpoint-stop",
            ),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-endpoint-stop-open",
    );
    assert_succeeded(&terminal);
    let reference = terminal.result.unwrap();
    let session_id = reference
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    worker.connection.fetch_result(reference.clone()).unwrap();
    worker.connection.acknowledge_result(reference).unwrap();

    remote.stop();
    let retained = project(
        &worker.connection,
        "paimon.snapshot.v1",
        &session_id,
        serde_json::json!({}),
    );
    assert_eq!(retained["overview"]["snapshotId"], 2);
    let failed = submit_remote_session_job(
        &worker.connection,
        "paimon.logical-preview.v1",
        "window-endpoint-stop",
        &session_id,
        &source,
        revision,
        serde_json::json!({"scope": {"kind": "table"}, "offset": 0, "limit": 1}),
        default_policy(),
        "credential-endpoint-stop-preview",
    );
    assert_eq!(JobState::try_from(failed.state).unwrap(), JobState::Failed);
    assert_eq!(
        failed
            .failure
            .as_ref()
            .and_then(|failure| failure.code.as_deref()),
        Some("sourceReadFailed")
    );
    worker.stop();
}

#[test]
fn public_worker_retains_adversarial_paimon_evidence_but_withholds_query() {
    let worker = ConnectedWorker::start();
    for (ordinal, name) in [
        "adversarial_manifest_list",
        "adversarial_manifest_name",
        "adversarial_data_file",
    ]
    .into_iter()
    .enumerate()
    {
        let source = local_table_source(&format!("source-{name}"), &fixture(name));
        let (session_id, opened) = open_session(
            &worker.connection,
            "window-adversarial",
            &format!("open-adversarial-{ordinal}"),
            source.clone(),
            default_policy(),
        );
        assert_eq!(opened["overview"]["containment"]["status"], "rejected");
        assert_eq!(opened["overview"]["query"]["status"], "disabled");
        assert!(
            !opened["overview"]["containment"]["rejections"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let blocked = submit_session_job(
            &worker.connection,
            "paimon.query.v1",
            "window-adversarial",
            &session_id,
            &source,
            serde_json::json!({"sql": "SELECT COUNT(*) FROM data"}),
            default_policy(),
        );
        assert_eq!(JobState::try_from(blocked.state).unwrap(), JobState::Failed);
        assert_eq!(
            blocked
                .failure
                .as_ref()
                .and_then(|failure| failure.code.as_deref()),
            Some("queryUnavailable")
        );
    }
    worker.stop();
}

#[test]
fn public_worker_cancels_paimon_generation_and_surfaces_worker_loss() {
    let mut worker = ConnectedWorker::start();
    let parent = tempfile::tempdir().unwrap();
    let generation_id = "generation-paimon-cancel";
    let prepared = worker
        .connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "paimon.generate.v1".into(),
                owner: owner(OwnerKind::Generation, "window-generation", generation_id),
                session_id: None,
                private_request: serde_json::to_vec(&serde_json::json!({
                    "scaleFactor": "1",
                    "tables": ["lineitem"],
                    "formats": ["paimon"]
                }))
                .unwrap(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: Some(output_authority(
                    parent.path(),
                    generation_id,
                    "tpch-paimon-canceled",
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
    assert!(!parent.path().join("tpch-paimon-canceled").exists());
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);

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
fn silo_default_worker_paimon_round_trip() {
    let worker = ConnectedWorker::start();
    let source = silo_source("source-silo-paimon", "revision-silo-paimon", "append_only");
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source.clone()),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-open",
        silo_credentials(),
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
    assert_eq!(opened["overview"]["snapshotId"], 2);
    assert!(
        opened["retainedAccount"]["paimonRetained"]["positiveObjectRevisions"]
            .as_u64()
            .unwrap()
            >= 1
    );
    worker.connection.acknowledge_result(reference).unwrap();

    let query = claim_query(
        &worker.connection,
        submit_with_credentials(
            &worker.connection,
            HostJobRequest {
                operation_key: "paimon.query.v1".into(),
                owner: owner(OwnerKind::Session, "window-silo", &session_id),
                session_id: Some(session_id.clone()),
                private_request: serde_json::to_vec(
                    &serde_json::json!({"sql": "SELECT id, name FROM data ORDER BY id"}),
                )
                .unwrap(),
                source_reference: source.source_reference.clone(),
                connection_revision: Some("revision-silo-paimon".into()),
                source_authority: None,
                output_authority: None,
            },
            default_policy(),
            "credential-silo-query",
            silo_credentials(),
        ),
    );
    assert_eq!(query.common.result_coverage.total_rows, 5);
    let child_reference =
        active_file_reference(&membership(&worker.connection, &session_id), "parquet");
    let child = project(
        &worker.connection,
        "paimon.child.parquet.structure.v1",
        &session_id,
        serde_json::json!({
            "fileReference": child_reference,
            "view": {"kind": "rowGroups", "offset": 0, "limit": 100}
        }),
    );
    assert!(child["total"].as_u64().unwrap() >= 1);
    worker.stop();
}

#[test]
#[ignore = "requires the pinned Silo controller environment with its endpoint stopped"]
fn silo_default_worker_paimon_endpoint_unavailable_is_typed() {
    let worker = ConnectedWorker::start();
    let source = silo_source(
        "source-silo-paimon-stopped",
        "revision-silo-paimon-stopped",
        "append_only",
    );
    let terminal = submit_with_credentials(
        &worker.connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, "window-silo", "open-silo-stopped"),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        },
        default_policy(),
        "credential-silo-stopped",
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
            feature = "format-orc"
        )))]
        let (catalog, adapter) =
            prisena_default_worker::paimon_adapter_runtime_for_tests(&platform).unwrap();
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            not(feature = "format-iceberg")
        ))]
        let (catalog, adapter) =
            prisena_default_worker::parquet_csv_avro_orc_paimon_adapter_runtime_for_tests(
                &platform,
            )
            .unwrap();
        #[cfg(all(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-iceberg",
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
            feature = "format-iceberg",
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
            feature = "format-iceberg",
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

fn open_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    source: SourceAuthority,
    policy: FrozenHostJobPolicy,
) -> (String, serde_json::Value) {
    let terminal = submit(
        connection,
        HostJobRequest {
            operation_key: "paimon.open.v1".into(),
            owner: owner(OwnerKind::Open, window_id, open_id),
            session_id: None,
            private_request: br#"{}"#.to_vec(),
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

fn membership(connection: &WorkerConnection, session_id: &str) -> serde_json::Value {
    project(
        connection,
        "paimon.membership.v1",
        session_id,
        account_page("dataFileIdentities"),
    )
}

fn account_page(kind: &str) -> serde_json::Value {
    serde_json::json!({"kind": kind, "parent": null, "offset": 0, "limit": 10_000})
}

fn active_file_reference(page: &serde_json::Value, format: &str) -> String {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["membership"] == "active" && item["fileFormat"] == format)
        .and_then(|item| item["fileReference"].as_str())
        .unwrap_or_else(|| panic!("missing active {format} child in {page}"))
        .to_owned()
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

fn policy_with_rows(rows: u64) -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            result_rows: rows,
            ..WorkerJobSettingsV1::default()
        },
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
        "table",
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
                connection_id: Some("connection-remote-paimon".into()),
                connection_revision: Some(connection_revision.into()),
                credential_binding_id: Some("binding-remote-paimon".into()),
                mount_id: Some("mount-remote-paimon".into()),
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

fn silo_source(source_reference: &str, connection_revision: &str, table: &str) -> SourceAuthority {
    let prefix = required_env("PRISENA_SILO_PREFIX");
    let paimon_prefix = required_env("PRISENA_SILO_PAIMON_PREFIX");
    let authorized_prefix = format!(
        "{}/{}",
        prefix.trim_matches('/'),
        paimon_prefix.trim_matches('/')
    );
    remote_table_source_with_endpoint(
        source_reference,
        connection_revision,
        &required_env("PRISENA_SILO_ENDPOINT"),
        &required_env("PRISENA_SILO_BUCKET"),
        &authorized_prefix,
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
        function_id: Some("paimon.generate".into()),
        operation_key: Some("paimon.generate.v1".into()),
        canonical_parent: canonical_parent.as_os_str().as_bytes().to_vec(),
        parent_device: metadata.dev(),
        parent_inode: metadata.ino(),
        child_name: Some(child_name.into()),
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/paimon")
        .join(name)
}

struct RemoteTableFixture {
    address: std::net::SocketAddr,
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
    fn new(root: &Path) -> Self {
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
        let thread = std::thread::spawn(move || {
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let request_state = Arc::clone(&server_state);
                        std::thread::spawn(move || {
                            serve_remote_table_request(stream, request_state)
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
            state,
            stop,
            thread: Some(thread),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.address)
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

fn serve_remote_table_request(mut stream: TcpStream, state: Arc<Mutex<RemoteTableState>>) {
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
    let Some(relative) = path.strip_prefix("/bucket/table/") else {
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

#[test]
fn checked_in_paimon_fixtures_are_regular_directories() {
    for name in ["append_only", "pk_dv", "orc_append", "avro_append"] {
        assert!(fixture(name).is_dir());
        assert!(fs::symlink_metadata(fixture(name)).unwrap().is_dir());
    }
}
