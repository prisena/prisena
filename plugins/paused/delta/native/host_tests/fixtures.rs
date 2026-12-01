//! Disposable Delta tables, recording fixtures and shared Host assertions.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::WriterProperties;
use prisena_core::{FormatJobTarget, LocalSourceSelection, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Page, Value};
use prisena_plugin_harness::state;
use serde_json::{Value as Json, json};

use super::checkpoint_fixtures;
use crate::host_query_tests::plugin_test_support::{HostedPlugin, RECORDED_MODIFIED_MILLIS};

pub(super) const FIXTURE_NAME: &str = "delta-json-v1";
pub(super) const CHECKPOINT_FIXTURE_NAME: &str = "delta-checkpoint-v2";
pub(super) const COMMIT_TIME: i64 = 1_735_689_600_000;
pub(super) static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Source {
    pub(crate) root: PathBuf,
    pub(super) cleanup: Option<PathBuf>,
}
impl Source {
    pub(super) fn checkpoint() -> Self {
        checkpoint_fixtures::source(checkpoint_fixtures::Topology::JsonSidecar, true)
    }
    pub(crate) fn new() -> Self {
        let parent = std::env::temp_dir().join(format!(
            "prisena-delta-host-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_SOURCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&parent).unwrap();
        let root = parent.join(FIXTURE_NAME);
        write_fixture(&root);
        Self {
            root: root.canonicalize().unwrap(),
            cleanup: Some(parent),
        }
    }
    pub(super) fn log(&self, version: u64) -> PathBuf {
        self.root.join(format!("_delta_log/{version:020}.json"))
    }
    pub(super) fn open(&self, hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
        let (session, bytes) = open_table(hosted, &self.root, "open-delta", b"{}").unwrap();
        let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
        open.validate().unwrap();
        (session, open)
    }
    pub(super) fn log_bytes(&self) -> u64 {
        (0..=1)
            .map(|v| std::fs::metadata(self.log(v)).unwrap().len())
            .sum()
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        if let Some(parent) = &self.cleanup {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}

/// The Browser Mock's Delta source: three JSON commits of one table that the
/// finite row profile admits. Version 0 writes `region=east`, version 1 adds
/// `region=west`, and version 2 overwrites the east file, so two data files
/// are active, one is a tombstone, and Preview and Query read 40 rows.
pub(crate) const ORDINARY_RECORDING_NAME: &str = "delta-ordinary-v1";

fn recording_part(ids: std::ops::Range<i64>) -> Vec<u8> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("label", DataType::Utf8, true),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from_iter_values(ids.clone())),
            Arc::new(StringArray::from_iter_values(
                ids.map(|n| format!("row-{n}")),
            )),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(
        &mut bytes,
        schema,
        Some(
            WriterProperties::builder()
                .set_max_row_group_row_count(Some(10))
                .build(),
        ),
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}

fn ordinary_recording_files() -> BTreeMap<String, Vec<u8>> {
    let schema = json!({"type":"struct","fields":[
        {"name":"id","type":"long","nullable":false,"metadata":{}},
        {"name":"label","type":"string","nullable":true,"metadata":{}},
        {"name":"region","type":"string","nullable":true,"metadata":{}}
    ]})
    .to_string();
    let parts = [
        (
            "region=east/part-00000.parquet",
            "east",
            recording_part(0..20),
        ),
        (
            "region=west/part-00001.parquet",
            "west",
            recording_part(20..40),
        ),
        (
            "region=east/part-00002.parquet",
            "east",
            recording_part(40..60),
        ),
    ];
    let add = |n: usize| {
        let (path, region, bytes) = &parts[n];
        json!({"add":{"path":path,"size":bytes.len(),"partitionValues":{"region":region},
            "modificationTime":COMMIT_TIME + 1000 * n as i64,"dataChange":true}})
    };
    let commit = |n: i64, operation: &str| json!({"commitInfo":{"timestamp":COMMIT_TIME + 1000 * n,"operation":operation}});
    let logs = [
        vec![
            json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
            json!({"metaData":{"id":"aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee","format":{"provider":"parquet","options":{}},
                "schemaString":schema,"partitionColumns":["region"],"configuration":{}}}),
            add(0),
            commit(0, "WRITE"),
        ],
        vec![add(1), commit(1, "WRITE")],
        vec![
            json!({"remove":{"path":parts[0].0,"deletionTimestamp":COMMIT_TIME + 2000,"dataChange":true}}),
            add(2),
            commit(2, "WRITE"),
        ],
    ];
    let mut files = BTreeMap::new();
    for (version, actions) in logs.iter().enumerate() {
        files.insert(format!("_delta_log/{version:020}.json"), ndjson(actions));
    }
    for (path, _, bytes) in parts {
        files.insert(path.to_owned(), bytes);
    }
    files
}

/// Check the fixture log and any local generated members, then stage the
/// complete generated table at the neutral recording location.
pub(crate) fn ordinary_recording() -> Source {
    let files = ordinary_recording_files();
    let tracked = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data")
        .canonicalize()
        .unwrap()
        .join(ORDINARY_RECORDING_NAME);
    if tracked.exists() {
        for (relative, bytes) in &files {
            let path = tracked.join(relative);
            let metadata = match std::fs::symlink_metadata(&path) {
                // A fresh checkout contains the log. Only the generated
                // Parquet members may be absent from that partial copy.
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound
                        && relative.ends_with(".parquet") =>
                {
                    continue;
                }
                result => result.unwrap_or_else(|error| panic!("fixture {relative}: {error}")),
            };
            assert!(
                metadata.is_file(),
                "fixture {relative} must be a regular file"
            );
            assert_eq!(
                &std::fs::read(path).unwrap(),
                bytes,
                "fixture {relative} differs; regenerate intentionally"
            );
        }
    } else {
        checkpoint_fixtures::write_files(&tracked, &files);
    }
    let root = PathBuf::from("/tmp/prisena-browser-mock").join(ORDINARY_RECORDING_NAME);
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }
    std::fs::create_dir_all(root.parent().unwrap()).unwrap();
    checkpoint_fixtures::write_files(&root, &files);
    Source {
        root: root.canonicalize().unwrap(),
        cleanup: None,
    }
}

pub(super) fn parquet(ids: &[i64], region: &str, evolved: bool) -> Vec<u8> {
    let mut fields = vec![
        Field::new("id", DataType::Int64, false),
        Field::new("label", DataType::Utf8, true),
        Field::new("region", DataType::Utf8, true),
    ];
    let mut arrays: Vec<ArrayRef> = vec![
        Arc::new(Int64Array::from(ids.to_vec())),
        Arc::new(StringArray::from(
            ids.iter()
                .map(|id| Some(format!("row-{id} · 测试")))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(vec![Some(region); ids.len()])),
    ];
    if evolved {
        fields.push(Field::new("score", DataType::Int64, true));
        arrays.push(Arc::new(Int64Array::from(
            ids.iter().map(|id| Some(id * 10)).collect::<Vec<_>>(),
        )));
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).unwrap();
    let props = WriterProperties::builder()
        .set_created_by("prisena Delta P3 fixture".into())
        .set_max_row_group_row_count(Some(2))
        .build();
    let mut bytes = Vec::new();
    {
        let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(props)).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }
    bytes
}
pub(super) fn schema(evolved: bool) -> String {
    let mut fields = vec![
        json!({"name":"id","type":"long","nullable":false,"metadata":{}}),
        json!({"name":"label","type":"string","nullable":true,"metadata":{}}),
        json!({"name":"region","type":"string","nullable":true,"metadata":{}}),
    ];
    if evolved {
        fields.push(json!({"name":"score","type":"long","nullable":true,"metadata":{}}));
    }
    json!({"type":"struct","fields":fields}).to_string()
}
pub(super) fn metadata(evolved: bool) -> Json {
    json!({"metaData":{"id":"11111111-2222-4333-8444-555555555555","name":"Local Delta JSON metadata","description":"Complete JSON replay fixture; payload reading is not admitted by P3","format":{"provider":"parquet","options":{}},"schemaString":schema(evolved),"partitionColumns":["region"],"configuration":{"delta.appendOnly":"false","fixture.longValue":if evolved { "retained · 证据 ".repeat(1200) } else { "initial".into() }},"createdTime":COMMIT_TIME}})
}
pub(super) fn add(
    path: &str,
    size: usize,
    region: &str,
    records: u64,
    minimum: i64,
    maximum: i64,
) -> Json {
    json!({"add":{"path":path,"partitionValues":{"region":region},"size":size,"modificationTime":COMMIT_TIME,"dataChange":true,"stats":json!({"numRecords":records,"minValues":{"id":minimum},"maxValues":{"id":maximum},"nullCount":{"id":0,"label":0}}).to_string()}})
}
pub(super) fn ndjson(actions: &[Json]) -> Vec<u8> {
    let mut out = Vec::new();
    for action in actions {
        serde_json::to_writer(&mut out, action).unwrap();
        out.push(b'\n');
    }
    out
}
fn fixture_files() -> BTreeMap<&'static str, Vec<u8>> {
    let old = parquet(&[1, 2], "east", false);
    let current = parquet(&[3, 4, 5], "west", true);
    let zero = ndjson(&[
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(false),
        add("region=east/part-00000.parquet", old.len(), "east", 2, 1, 2),
        json!({"commitInfo":{"timestamp":COMMIT_TIME,"operation":"WRITE","operationParameters":{"mode":"Append"}}}),
    ]);
    let one = ndjson(&[
        metadata(true),
        json!({"remove":{"path":"region=east/part-00000.parquet","deletionTimestamp":COMMIT_TIME+1000,"dataChange":true}}),
        add(
            "region=west/part-00001.parquet",
            current.len(),
            "west",
            3,
            3,
            5,
        ),
        // This real declaration omits timestamp; never replace it by file mtime.
        json!({"commitInfo":{"operation":"MERGE"}}),
    ]);
    BTreeMap::from([
        ("_delta_log/00000000000000000000.json", zero),
        ("_delta_log/00000000000000000001.json", one),
        ("region=east/part-00000.parquet", old),
        ("region=west/part-00001.parquet", current),
    ])
}
fn write_fixture(root: &Path) {
    let expected = fixture_files();
    if root.exists() {
        for (relative, bytes) in &expected {
            let path = root.join(relative);
            let meta = std::fs::symlink_metadata(&path).unwrap();
            assert!(meta.is_file() && !meta.file_type().is_symlink());
            assert_eq!(meta.len(), bytes.len() as u64);
            assert_eq!(
                &std::fs::read(path).unwrap(),
                bytes,
                "fixture {relative} differs; regenerate intentionally"
            );
        }
        return;
    }
    std::fs::create_dir(root).unwrap();
    for (relative, bytes) in expected {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        file.write_all(&bytes).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(RECORDED_MODIFIED_MILLIS))
            .unwrap();
    }
}

pub(crate) fn open_table(
    hosted: &HostedPlugin,
    root: &Path,
    request_id: &str,
    payload: &[u8],
) -> Result<(String, Vec<u8>), Box<JobSnapshot>> {
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            request_id,
            LocalSourceSelection::TableRoot(root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request_id.into(),
            },
            PrivateFormatPayload::new(payload.to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    if state(&terminal) != JobState::Succeeded {
        return Err(Box::new(terminal));
    }
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    Ok((session, result.private_result))
}
pub(super) fn projected(
    hosted: &HostedPlugin,
    session: &str,
    operation: &str,
    request: Json,
) -> Page {
    let result: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        operation,
        session,
        &serde_json::to_vec(&request).unwrap(),
    ))
    .unwrap();
    result.validate().unwrap();
    result.page
}
pub(super) fn value<'a>(page: &'a Page, label: &str) -> &'a Value {
    page.blocks
        .iter()
        .filter_map(|b| match b {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|r| r.label == label)
        .map(|r| &r.value)
        .unwrap()
}

/// A landing page's linked figure, by its label: the words its way in draws.
pub(crate) fn linked_figure(page: &prisena_model::document::Page, label: &str) -> String {
    page.blocks
        .iter()
        .find_map(|block| match block {
            prisena_model::document::Block::KeyValues { rows, .. } => {
                rows.iter().find(|row| row.label == label)
            }
            _ => None,
        })
        .map(|row| match &row.value {
            prisena_model::document::Value::Link { label, .. } => label.clone(),
            other => panic!("{label} is a linked figure, not {other:?}"),
        })
        .unwrap_or_else(|| panic!("missing figure {label}"))
}
