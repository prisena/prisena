use super::*;
use prisena_core::{
    HostSessionAttachment, HostSessionSourceAccess, RemoteRangeSelection,
    hdfs_settings::HdfsConnectionSettingsV2,
};
use prisena_model::RemoteReadBudgetPolicy;
use prisena_storage_access::{
    Backend, BackendFuture, DirectoryBatch, EntryKind, EntryStat, IoContext, ListRequest,
    ReadRangeRequest, RemoteLocator, RevisionWitness, StatRequest, StorageFailure,
    StorageSessionKey, hdfs::HdfsBackend,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

const SOURCE_NAME: &str = "remote-demo.parquet";
const SOURCE_PATH: &str = "loopback:///parity/demo.parquet";
const SOURCE_MODIFIED: &str = "1970-01-01T00:02:03Z";

#[cfg(target_os = "macos")]
#[path = "protected_hdfs_range_tests.rs"]
mod protected_hdfs;

struct MemoryParquet {
    bytes: Arc<[u8]>,
    witness: RevisionWitness,
    reads: AtomicU64,
    read_bytes: AtomicU64,
}

#[derive(Clone)]
struct MemoryBackend(Arc<MemoryParquet>);

impl Backend for MemoryBackend {
    fn list(&self, _: ListRequest, _: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async { Err(StorageFailure::PermissionDenied) })
    }

    fn stat(&self, _: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async move {
            io.request()?;
            io.attempt()?;
            Ok(EntryStat {
                kind: EntryKind::File,
                witness: Some(self.0.witness.clone()),
                hdfs: None,
                attributes: None,
            })
        })
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async move {
            io.request()?;
            io.attempt()?;
            let length = u64::from(request.length);
            let first = usize::try_from(request.offset).map_err(|_| StorageFailure::Protocol)?;
            let end = first
                .checked_add(request.length as usize)
                .ok_or(StorageFailure::Protocol)?;
            let bytes = self
                .0
                .bytes
                .get(first..end)
                .ok_or(StorageFailure::Protocol)?;
            let mut allowance = io.source_io(length)?;
            allowance.consumed(length)?;
            self.0.reads.fetch_add(1, Ordering::Relaxed);
            self.0.read_bytes.fetch_add(length, Ordering::Relaxed);
            Ok(bytes.into())
        })
    }
}

impl MemoryBackend {
    fn demo() -> Self {
        let bytes = std::fs::read(demo_fixture()).unwrap();
        Self(Arc::new(MemoryParquet {
            witness: RevisionWitness::Loopback {
                device: 1078,
                inode: 1083,
                len: bytes.len() as u64,
                mtime_seconds: 123,
                mtime_nanoseconds: 0,
                ctime_seconds: 123,
                ctime_nanoseconds: 0,
            },
            bytes: bytes.into(),
            reads: AtomicU64::new(0),
            read_bytes: AtomicU64::new(0),
        }))
    }

    fn open(&self, hosted: &HostedPlugin, payload: &[u8]) -> (String, Value) {
        let backend = self.clone();
        let (attachment, result) = open_range(
            hosted,
            "memory-parquet-open",
            RemoteRangeSelection {
                session_key: Self::key(),
                resolve_session: Box::new(move |storage, key| {
                    storage.session(key.clone(), || backend.clone())
                }),
                locator: RemoteLocator::relative("demo.parquet".into()).unwrap(),
                picked_file: None,
                protocol: "loopback".into(),
                source_name: SOURCE_NAME.into(),
                source_path: SOURCE_PATH.into(),
            },
            payload,
        );
        (attachment.session_handle, result)
    }

    fn key() -> StorageSessionKey {
        StorageSessionKey {
            connection_id: "range-test".into(),
            connection_revision: "range-test-revision".into(),
            credential_binding: "range-test-binding".into(),
            trust_epoch: 1,
        }
    }

    fn expected_revision(&self) -> String {
        let key = Self::key();
        let revision = key.connection_revision.as_bytes();
        let mut digest = Sha256::new();
        digest.update((revision.len() as u64).to_be_bytes());
        digest.update(revision);
        digest.update(self.0.witness.canonical_bytes());
        let digest = format!("{:x}", digest.finalize());
        format!("loopback-{}", &digest[..24])
    }

    fn counts(&self) -> (u64, u64) {
        (
            self.0.reads.load(Ordering::Relaxed),
            self.0.read_bytes.load(Ordering::Relaxed),
        )
    }
}

fn open_range(
    hosted: &HostedPlugin,
    request_id: &str,
    selection: RemoteRangeSelection,
    payload: &[u8],
) -> (HostSessionAttachment, Value) {
    hosted
        .workbench
        .accept_remote_range_source("parquet.open.v1", request_id, selection)
        .unwrap();
    finish_range_open(hosted, request_id, payload)
}

fn finish_range_open(
    hosted: &HostedPlugin,
    request_id: &str,
    payload: &[u8],
) -> (HostSessionAttachment, Value) {
    let job = hosted
        .workbench
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request_id.into(),
            },
            PrivateFormatPayload::new(payload.to_vec()).unwrap(),
            HostedWorker::policy(),
        )
        .unwrap();
    let result = hosted
        .claim(&job, |result| {
            Ok(serde_json::from_slice(&result.private_result)?)
        })
        .unwrap();
    (result.receipt.attachment.unwrap(), result.payload)
}

#[cfg(target_os = "macos")]
fn stock_ha_range_selection() -> (
    Vec<std::net::SocketAddr>,
    impl Fn(&str) -> RemoteRangeSelection,
) {
    let endpoints = std::env::var("PRISENA_TEST_HA_NAME_NODES").unwrap();
    let nodes: Vec<std::net::SocketAddr> = endpoints
        .split(',')
        .map(|entry| entry.parse().unwrap())
        .collect();
    assert_eq!(nodes.len(), 2);
    assert!(nodes.iter().all(|endpoint| endpoint.ip().is_loopback()));
    let ports = std::env::var("PRISENA_TEST_HA_DATA_PORTS").unwrap();
    let ports: Vec<u16> = ports.split(',').map(|port| port.parse().unwrap()).collect();
    assert_eq!(ports.len(), 3);
    let name_nodes: Vec<_> = nodes
        .iter()
        .map(|node| json!({"endpoint":{"host":"127.0.0.1","port":node.port()}}))
        .collect();
    let data_nodes: Vec<_> = ports
        .iter()
        .map(|port| json!({"host":"localhost","port":port}))
        .collect();
    let settings: HdfsConnectionSettingsV2 = serde_json::from_value(json!({
        "schemaVersion": 2, "authentication": {"kind":"simple","userName":"reader"},
        "nameNodes": name_nodes, "minimumProtection":"followCluster", "dataNodeAddressMode":"hostname",
        "dataNodeAllowlist":data_nodes,
    })).unwrap();
    let first = nodes[0];
    let select = move |path: &str| {
        let settings = settings.clone();
        RemoteRangeSelection {
            session_key: StorageSessionKey {
                connection_id: "stock-ha".into(),
                connection_revision: "stock-ha-1".into(),
                credential_binding: "anonymous".into(),
                trust_epoch: 0,
            },
            resolve_session: Box::new(move |storage, key| {
                let backend = HdfsBackend::new(settings.config())?;
                storage.session(key.clone(), || backend)
            }),
            locator: RemoteLocator::relative(path.strip_prefix('/').unwrap().into()).unwrap(),
            picked_file: None,
            protocol: "hdfs".into(),
            source_name: path.rsplit('/').next().unwrap().into(),
            source_path: format!("hdfs://{first}{path}"),
        }
    };
    (nodes, select)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses the stock HA fixture and the exact built confined Parquet Worker"]
fn stock_ha_parquet_matches_local_through_a_confined_worker() {
    use prisena_core::hdfs_checks::{HdfsAuthenticationMethod, HdfsLinkProtection};

    let (nodes, select) = stock_ha_range_selection();
    let hosted = HostedPlugin::spawn("parquet");
    let (local, local_open) = hosted
        .open_file("parquet.open.v1", &demo_fixture(), b"{}")
        .unwrap();
    let (remote, remote_open) = open_range(
        &hosted,
        "stock-ha-open",
        select("/browse/oracle.parquet"),
        b"{}",
    );
    let HostSessionSourceAccess::HdfsRange { protection } = remote.source_access else {
        panic!("expected the stock HA source attachment")
    };
    assert_eq!(protection.authentication, HdfsAuthenticationMethod::Simple);
    assert_eq!(protection.responding_name_node, Some(nodes[1].to_string()));
    assert_eq!(protection.name_node, HdfsLinkProtection::None);
    assert_eq!(protection.data_node, Some(HdfsLinkProtection::None));
    assert_eq!(
        open_comparable(serde_json::from_slice(&local_open).unwrap()),
        open_comparable(remote_open)
    );
    assert_paired_reads(&hosted, &local, &remote.session_handle);
    hosted.release_file(&remote.session_handle).unwrap();
    hosted.release_file(&local).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses the real Hadoop HA erasure coding and encryption zone fixtures"]
fn stock_ha_refuses_both_unsupported_layouts_on_open_and_live_read() {
    let (_, select) = stock_ha_range_selection();
    let hosted = HostedPlugin::spawn("parquet");
    let cases = [
        (
            "erasure-coded",
            "/browse/erasure-coded/oracle.parquet",
            "/browse/live-erasure-coded.parquet",
        ),
        (
            "encryption-zone",
            "/browse/encryption-zone/oracle.parquet",
            "/browse/live-encryption-zone/oracle.parquet",
        ),
    ];
    let row_groups = br#"{"offset":0,"limit":2}"#;
    let preview = json!({"request":{"scope":{"kind":"file"}},"offset":0,"limit":5});
    let mut live = Vec::new();
    for (subject, unavailable, original) in cases {
        let request = format!("stock-unavailable-{subject}");
        hosted
            .workbench
            .accept_remote_range_source("parquet.open.v1", &request, select(unavailable))
            .unwrap();
        let job = hosted
            .workbench
            .submit_job(
                "parquet.open.v1",
                &FormatJobTarget::Opening {
                    open_request_id: request,
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedWorker::policy(),
            )
            .unwrap();
        assert_unsupported_layout(&hosted.wait_terminal(&job), subject);
        let (attachment, _) = open_range(
            &hosted,
            &format!("stock-live-{subject}"),
            select(original),
            b"{}",
        );
        let handle = attachment.session_handle;
        assert!(
            !hosted
                .preview(&handle, json!({"kind":"file"}), 0, 5)
                .is_empty()
        );
        let retained = hosted.project("parquet.row-groups.v1", &handle, row_groups);
        live.push((subject, handle, retained));
    }
    stock_fixture_control(&["replace-live-layouts"]);
    for (subject, handle, retained) in live {
        let detected = hosted
            .live_read("parquet.preview.v1", &handle, preview.clone())
            .unwrap_err();
        assert_unsupported_layout(&detected, subject);
        let fenced = hosted
            .workbench
            .submit_job(
                "parquet.preview.v1",
                &FormatJobTarget::Session {
                    session_handle: handle.clone(),
                },
                PrivateFormatPayload::new(serde_json::to_vec(&preview).unwrap()).unwrap(),
                HostedWorker::policy(),
            )
            .unwrap_err();
        let failure = fenced.operation_failure.unwrap();
        assert_eq!(failure.code, "unsupportedSource");
        assert_eq!(failure.subject, subject);
        assert_eq!(
            hosted.project("parquet.row-groups.v1", &handle, row_groups),
            retained
        );
        hosted.release_file(&handle).unwrap();
        println!(
            "Stock {subject} refused both Open and live Preview while preserving retained evidence"
        );
    }
}

#[cfg(target_os = "macos")]
fn assert_unsupported_layout(snapshot: &JobSnapshot, subject: &str) {
    assert_eq!(state(snapshot), JobState::Failed);
    assert!(snapshot.result.is_none());
    let failure = snapshot.failure.as_ref().unwrap();
    assert_eq!(failure.code.as_deref(), Some("unsupportedSource"));
    assert_eq!(failure.subject.as_deref(), Some(subject));
}

#[test]
#[ignore = "requires the stock SIMPLE Hadoop fixture"]
fn stock_fixture_hdfs_parquet_matches_local_reads_and_rejects_drift() {
    use prisena_core::hdfs_checks::{HdfsAuthenticationMethod, HdfsLinkProtection};
    let host = std::env::var("PRISENA_HDFS_FIXTURE_HOST").unwrap();
    assert_eq!(host, "127.0.0.1");
    let port: u16 = std::env::var("PRISENA_HDFS_FIXTURE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let data_node_port: u16 = std::env::var("PRISENA_HDFS_FIXTURE_DN_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let user = std::env::var("PRISENA_HDFS_FIXTURE_USER").unwrap();
    let oracle = std::env::var("PRISENA_HDFS_FIXTURE_PATH").unwrap();
    let mutable = std::env::var("PRISENA_HDFS_FIXTURE_MUTABLE_PATH").unwrap();
    let settings: HdfsConnectionSettingsV2 = serde_json::from_value(json!({
        "schemaVersion": 2, "authentication": { "kind": "simple", "userName": user },
        "nameNodes": [{ "endpoint": { "host": host, "port": port } }],
        "minimumProtection": "followCluster", "dataNodeAddressMode": "ip",
        "dataNodeAllowlist": [{ "host": "127.0.0.1", "port": data_node_port }],
    }))
    .unwrap();
    let hosted = HostedPlugin::start("parquet");
    let (local, local_open) = hosted
        .open_file("parquet.open.v1", &demo_fixture(), b"{}")
        .unwrap();
    let select = |path: &str| {
        let settings = settings.clone();
        RemoteRangeSelection {
            session_key: StorageSessionKey {
                connection_id: "stock-simple".into(),
                connection_revision: "stock-simple-1".into(),
                credential_binding: "anonymous".into(),
                trust_epoch: 0,
            },
            resolve_session: Box::new(move |storage, key| {
                let backend = HdfsBackend::new(settings.config())?;
                storage.session(key.clone(), || backend)
            }),
            locator: RemoteLocator::relative(path.strip_prefix('/').unwrap().into()).unwrap(),
            picked_file: None,
            protocol: "hdfs".into(),
            source_name: path.rsplit('/').next().unwrap().into(),
            source_path: format!("hdfs://127.0.0.1:{port}{path}"),
        }
    };
    let (remote, remote_open) = open_range(&hosted, "stock-open", select(&oracle), b"{}");
    let HostSessionSourceAccess::HdfsRange { protection } = remote.source_access else {
        panic!("the actual HDFS links must appear in the Host attachment")
    };
    assert_eq!(protection.authentication, HdfsAuthenticationMethod::Simple);
    assert_eq!(protection.name_node, HdfsLinkProtection::None);
    assert_eq!(protection.data_node, Some(HdfsLinkProtection::None));
    assert_eq!(
        open_comparable(serde_json::from_slice(&local_open).unwrap()),
        open_comparable(remote_open)
    );
    assert_paired_reads(&hosted, &local, &remote.session_handle);

    let (old, _) = open_range(&hosted, "stock-mutable", select(&mutable), b"{}");
    let preview = json!({ "request": { "scope": { "kind": "file" } }, "offset": 0, "limit": 5 });
    let row_groups = br#"{"offset":0,"limit":2}"#;
    let retained = hosted.project("parquet.row-groups.v1", &old.session_handle, row_groups);
    mutate_stock_fixture("simple", "append");
    let error = hosted
        .live_read("parquet.preview.v1", &old.session_handle, preview.clone())
        .unwrap_err();
    assert_eq!(
        error.failure.unwrap().code.as_deref(),
        Some("sourceChanged")
    );
    assert_eq!(
        hosted.project("parquet.row-groups.v1", &old.session_handle, row_groups),
        retained
    );

    mutate_stock_fixture("simple", "rewrite");
    hosted
        .workbench
        .reopen_session_source(&old.session_handle, "stock-before-rewrite", None)
        .unwrap();
    let (before_rewrite, before) = finish_range_open(&hosted, "stock-before-rewrite", b"{}");
    mutate_stock_fixture("simple", "rewrite");
    let error = hosted
        .live_read(
            "parquet.preview.v1",
            &before_rewrite.session_handle,
            preview.clone(),
        )
        .unwrap_err();
    assert_eq!(
        error.failure.unwrap().code.as_deref(),
        Some("sourceChanged")
    );
    hosted
        .workbench
        .reopen_session_source(&before_rewrite.session_handle, "stock-rewritten", None)
        .unwrap();
    let (latest, rewritten) = finish_range_open(&hosted, "stock-rewritten", b"{}");
    assert_ne!(
        before["overview"]["sourceRevision"],
        rewritten["overview"]["sourceRevision"]
    );
    assert_eq!(
        hosted.preview(&local, json!({"kind":"file"}), 0, 5),
        hosted.preview(&latest.session_handle, json!({"kind":"file"}), 0, 5)
    );
    mutate_stock_fixture("simple", "delete");
    let error = hosted
        .live_read("parquet.preview.v1", &latest.session_handle, preview)
        .unwrap_err();
    assert_eq!(
        error.failure.unwrap().code.as_deref(),
        Some("objectUnavailable")
    );
    mutate_stock_fixture("simple", "rewrite");
}

fn mutate_stock_fixture(profile: &str, action: &str) {
    stock_fixture_control(&["mutate", action, "--profile", profile]);
}

fn stock_fixture_control(command: &[&str]) {
    let docker = std::env::var("PRISENA_HDFS_FIXTURE_DOCKER").unwrap_or_else(|_| "docker".into());
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spikes/hdfs-app-acceptance/acceptance.py"
    );
    let container = std::env::var("PRISENA_HDFS_FIXTURE_CONTAINER")
        .expect("set the owned fixture container ID");
    let run_id =
        std::env::var("PRISENA_HDFS_FIXTURE_RUN_ID").expect("set the owned fixture run ID");
    let status = std::process::Command::new("python3")
        .args(["-I", "-B", script, "--docker", &docker])
        .args(command)
        .args(["--container-id", &container, "--run-id", &run_id])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "stock HDFS fixture control {command:?} failed"
    );
}

pub(super) fn open_comparable(mut open: Value) -> Value {
    let facts: Vec<_> = [
        "sessionId",
        "sourceName",
        "sourcePath",
        "sourceRevision",
        "modifiedAt",
    ]
    .into_iter()
    .map(|key| open["overview"][key].as_str().unwrap().to_owned())
    .collect();
    fn replace_facts(value: &mut Value, facts: &[String]) {
        match value {
            Value::String(text) if facts.contains(text) => *text = "[provenance]".into(),
            Value::Array(elements) => elements
                .iter_mut()
                .for_each(|value| replace_facts(value, facts)),
            Value::Object(fields) => {
                if fields
                    .get("label")
                    .is_some_and(|value| value == "Retained account")
                {
                    // The retained paths and display facts have different lengths.
                    fields.remove("value");
                }
                fields
                    .values_mut()
                    .for_each(|value| replace_facts(value, facts));
            }
            _ => {}
        }
    }
    replace_facts(&mut open, &facts);
    open
}

#[test]
fn parquet_range_and_descriptor_share_open_preview_page_and_sql_results() {
    let hosted = HostedPlugin::start("parquet");
    let (local, local_open) = hosted
        .open_file("parquet.open.v1", &demo_fixture(), b"{}")
        .unwrap();
    let backend = MemoryBackend::demo();
    let (remote, remote_open) = backend.open(&hosted, b"{}");
    assert_eq!(remote_open["overview"]["sourceName"], SOURCE_NAME);
    assert_eq!(remote_open["overview"]["sourcePath"], SOURCE_PATH);
    assert_eq!(
        remote_open["overview"]["sourceRevision"],
        backend.expected_revision()
    );
    assert_eq!(remote_open["overview"]["modifiedAt"], SOURCE_MODIFIED);
    assert_eq!(
        open_comparable(serde_json::from_slice(&local_open).unwrap()),
        open_comparable(remote_open)
    );
    assert_paired_reads(&hosted, &local, &remote);
    assert!(backend.counts().0 > 0);
}

pub(super) fn assert_paired_reads(hosted: &HostedPlugin, local: &str, remote: &str) {
    assert_eq!(
        hosted.preview(local, json!({ "kind": "file" }), 0, 5),
        hosted.preview(remote, json!({ "kind": "file" }), 0, 5),
    );
    let page = json!({ "rowGroup": 0, "column": 0, "page": 0 });
    assert_eq!(
        hosted
            .live_read("parquet.page-introspect.v1", local, page.clone())
            .unwrap(),
        hosted
            .live_read("parquet.page-introspect.v1", remote, page.clone())
            .unwrap(),
    );
    let window = json!({ "request": { "rowGroup": 0, "column": 0, "page": 0, "view": "stored" }, "window": 0 });
    assert_eq!(
        hosted
            .live_read("parquet.page-bytes.v1", local, window.clone())
            .unwrap(),
        hosted
            .live_read("parquet.page-bytes.v1", remote, window)
            .unwrap(),
    );
    let sql = "SELECT trip_id FROM data ORDER BY trip_id LIMIT 10";
    let local_query = hosted.claim_query(local, sql);
    let remote_query = hosted.claim_query(remote, sql);
    let (_, _, local_rows) = decode_frame(&local_query.frame);
    let (_, _, remote_rows) = decode_frame(&remote_query.frame);
    assert_eq!(rows(&local_rows), 10);
    assert_eq!(local_rows, remote_rows);
}

#[test]
fn parquet_preview_charges_the_same_request_and_byte_limits_for_both_backings() {
    let hosted = HostedPlugin::start("parquet");
    let backend = MemoryBackend::demo();
    let (remote, _) = backend.open(&hosted, b"{}");
    let before = backend.counts();
    let scope = json!({ "kind": "file" });
    let expected = hosted.preview(&remote, scope.clone(), 0, 5);
    let after = backend.counts();
    let reads = after.0 - before.0;
    let bytes = after.1 - before.1;
    assert!(reads > 0 && bytes > 1);
    hosted.release_file(&remote).unwrap();

    for (logical_requests, source_bytes, failure) in [
        (reads + 1, bytes, None),
        (reads, bytes, Some("readRequestLimit")),
        (reads + 1, bytes - 1, Some("readByteLimit")),
    ] {
        let mut budget = RemoteReadBudgetPolicy::default();
        budget.operations.live_read.logical_requests = logical_requests;
        budget.operations.live_read.source_bytes = source_bytes;
        let policy = serde_json::to_vec(&json!({ "remoteReadBudget": budget })).unwrap();
        let (local, _) = hosted
            .open_file("parquet.open.v1", &demo_fixture(), &policy)
            .unwrap();
        let (remote, _) = backend.open(&hosted, &policy);
        let preview = json!({ "request": { "scope": scope }, "offset": 0, "limit": 5 });
        for session in [&local, &remote] {
            let result = hosted.live_read("parquet.preview.v1", session, preview.clone());
            if let Some(code) = failure {
                assert_eq!(
                    result.unwrap_err().failure.unwrap().code.as_deref(),
                    Some(code)
                );
            } else {
                assert_eq!(result.unwrap(), expected);
            }
            hosted.release_file(session).unwrap();
        }
    }
}
