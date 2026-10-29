//! Real compiled Delta adapter/runtime/Host tests over generated local tables.
//! Fixtures contain complete JSON and real checkpoint metadata. Data Parquet
//! files are real test data, but this metadata slice never reads their rows.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use datafusion::arrow::array::{ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::WriterProperties;
use prisena_model::document::{
    Block, DocumentOutlineResultV1, DocumentPageResultV1, OpenDocumentResultV1, Page, Value,
};
use serde_json::{Value as Json, json};

use super::*;

#[path = "delta_actions_host_tests.rs"]
mod actions_tests;

#[path = "delta_checkpoint_fixtures.rs"]
pub(super) mod checkpoint_fixtures;
#[path = "delta_checkpoint_host_tests.rs"]
mod checkpoint_tests;
#[cfg(all(feature = "query", target_os = "macos"))]
#[path = "delta_footer_host_tests.rs"]
mod footer_host_tests;
#[path = "delta_large_version_tests.rs"]
mod large_version_tests;
#[cfg(all(feature = "query", target_os = "macos"))]
#[path = "delta_normal_rows_tests.rs"]
mod normal_rows_tests;
#[path = "delta_ordinary_fixture.rs"]
mod ordinary_fixture;
#[path = "delta_row_source_tests.rs"]
mod row_source_tests;

pub(super) fn write_ordinary_conformance(root: &Path) {
    ordinary_fixture::fixture(root, "normal");
}

pub(super) const FIXTURE_NAME: &str = "delta-json-v1";
pub(super) const CHECKPOINT_FIXTURE_NAME: &str = "delta-checkpoint-v2";
const COMMIT_TIME: i64 = 1_735_689_600_000;
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

pub(super) struct Source {
    pub(super) root: PathBuf,
    cleanup: Option<PathBuf>,
}
impl Source {
    pub(super) fn checkpoint() -> Self {
        checkpoint_fixtures::source(checkpoint_fixtures::Topology::JsonSidecar, true)
    }
    pub(super) fn new() -> Self {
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
    /// One neutral directory, with the same generated source saved beside the
    /// other canonical fixtures. Existing content must match; never overwrite.
    pub(super) fn recording() -> Self {
        let tracked = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data")
            .canonicalize()
            .unwrap()
            .join(FIXTURE_NAME);
        write_fixture(&tracked);
        let parent = PathBuf::from("/tmp/prisena-browser-mock");
        std::fs::create_dir_all(&parent).unwrap();
        let root = parent.join(FIXTURE_NAME);
        write_fixture(&root);
        Self {
            root: root.canonicalize().unwrap(),
            cleanup: None,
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

pub(super) fn checkpoint_recording() -> Source {
    checkpoint_fixtures::recording()
}

/// The Browser Mock's Delta source: three JSON commits of one table that the
/// finite row profile admits. Version 0 writes `region=east`, version 1 adds
/// `region=west`, and version 2 overwrites the east file, so two data files
/// are active, one is a tombstone, and Preview and Query read 40 rows.
pub(super) const ORDINARY_RECORDING_NAME: &str = "delta-ordinary-v1";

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

/// Writes the tracked fixture when it is absent, else checks it is the one
/// this generator writes, then records from a copy at the neutral location.
pub(super) fn ordinary_recording() -> Source {
    let files = ordinary_recording_files();
    let tracked = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data")
        .canonicalize()
        .unwrap()
        .join(ORDINARY_RECORDING_NAME);
    checkpoint_fixtures::write_files(&tracked, &files);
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

fn parquet(ids: &[i64], region: &str, evolved: bool) -> Vec<u8> {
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
fn schema(evolved: bool) -> String {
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
fn metadata(evolved: bool) -> Json {
    json!({"metaData":{"id":"11111111-2222-4333-8444-555555555555","name":"Local Delta JSON metadata","description":"Complete JSON replay fixture; payload reading is not admitted by P3","format":{"provider":"parquet","options":{}},"schemaString":schema(evolved),"partitionColumns":["region"],"configuration":{"delta.appendOnly":"false","fixture.longValue":if evolved { "retained · 证据 ".repeat(1200) } else { "initial".into() }},"createdTime":COMMIT_TIME}})
}
fn add(path: &str, size: usize, region: &str, records: u64, minimum: i64, maximum: i64) -> Json {
    json!({"add":{"path":path,"partitionValues":{"region":region},"size":size,"modificationTime":COMMIT_TIME,"dataChange":true,"stats":json!({"numRecords":records,"minValues":{"id":minimum},"maxValues":{"id":maximum},"nullCount":{"id":0,"label":0}}).to_string()}})
}
fn ndjson(actions: &[Json]) -> Vec<u8> {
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
        file.set_modified(UNIX_EPOCH + Duration::from_millis(super::RECORDED_MODIFIED_MILLIS))
            .unwrap();
    }
}

pub(super) fn open_table(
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
fn projected(hosted: &HostedPlugin, session: &str, operation: &str, request: Json) -> Page {
    let result: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        operation,
        session,
        &serde_json::to_vec(&request).unwrap(),
    ))
    .unwrap();
    result.validate().unwrap();
    result.page
}
fn value<'a>(page: &'a Page, label: &str) -> &'a Value {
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

#[test]
fn delta_host_opens_a_real_directory_recipe_and_every_retained_function() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let (session, open) = source.open(&hosted);
    assert_eq!(open.overview.source_name, FIXTURE_NAME);
    assert_eq!(open.overview.file_size, None);
    assert_eq!(open.overview.modified_at, None);
    assert!(open.overview.query_tables.is_empty());
    let overview = serde_json::to_value(&open.overview).unwrap();
    assert!(overview.get("fileSize").is_none());
    assert!(overview.get("modifiedAt").is_none());
    let landing = &open.document.pages[0];
    assert_eq!(linked_figure(landing, "Version"), "1");
    assert_eq!(linked_figure(landing, "Data files"), "1");
    assert_eq!(value(landing, "JSON commits"), &Value::count(2));
    assert_eq!(
        value(landing, "Captured log bytes"),
        &Value::bytes(source.log_bytes())
    );
    assert_eq!(
        hosted.describes_function("delta.query"),
        cfg!(feature = "query")
    );
    assert!(hosted.describes_function("delta.preview"));
    assert_eq!(hosted.live_reads, ["delta.physical", "delta.preview"]);
    assert!(open.overview.query_columns.is_empty());
    assert!(
        !open
            .document
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    let active = source.root.join("region=west/part-00001.parquet");
    let retired = source.root.join("region=east/part-00000.parquet");
    assert_eq!(row_source_tests::source_descriptor_count::<8>(&active), 0);
    assert_eq!(row_source_tests::source_descriptor_count::<8>(&retired), 0);
    // Query is now declared. This fixture's unadmitted configuration is a
    // native Session refusal, not an absent Host operation. In a Query build,
    // observe that precise first cause at the real Worker's terminal boundary.
    #[cfg(feature = "query")]
    for sql in ["SELECT * FROM data", "SELECT COUNT(*) FROM data"] {
        let query = hosted.submit_function_query("delta.query", &session, sql);
        let failed = hosted.wait_terminal(&query);
        assert_eq!(state(&failed), JobState::Failed, "{failed:?}");
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("deltaRowsUnsupported"),
            "{failed:?}"
        );
        assert!(
            failed.result.is_none(),
            "a refused Session publishes no rows"
        );
        assert!(
            hosted.connection.is_live(),
            "native refusal preserves this Worker"
        );
        assert_eq!(row_source_tests::source_descriptor_count::<8>(&active), 0);
        assert_eq!(row_source_tests::source_descriptor_count::<8>(&retired), 0);
    }
    let schema = projected(&hosted, &session, "delta.schema.v1", json!({}));
    assert!(
        matches!(schema.blocks.iter().find(|b| matches!(b, Block::TreeTable { .. })).unwrap(),Block::TreeTable { total:Some(4),rows,.. } if rows.iter().any(|r| r.cells[0]==Value::text("score")) && rows.iter().all(|r| r.id != "field-0"))
    );
    let history = projected(&hosted, &session, "delta.history.v1", json!({}));
    // The page opens with its figures (D26); its picture draws each real
    // commit's actions, and its listing follows.
    assert!(matches!(
        &history.blocks[0],
        Block::KeyValues {
            layout: Some(prisena_model::document::KeyValuesLayout::Metrics),
            ..
        }
    ));
    assert!(matches!(
        &history.blocks[1],
        Block::KeyValues { layout: Some(layout), rows, .. }
            if *layout == prisena_model::document::KeyValuesLayout::Series && rows.len() == 2
    ));
    let Some(Block::Table { rows, .. }) = history
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][2], Value::timestamp("2025-01-01T00:00:00.000Z"));
    assert_eq!(rows[1][2], Value::absent("not declared"));
    assert_eq!(rows[1][3], Value::text("MERGE"));
    let files = projected(&hosted, &session, "delta.files.v1", json!({}));
    assert!(
        matches!(files.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(),Block::Table{total:Some(1),rows,..} if rows[0][1]==Value::text("region=west/part-00001.parquet") && rows[0][4]==Value::count(3))
    );
    let _: Page = projected(&hosted, &session, "delta.files.v1", json!({"file":0}));
    let outline: DocumentOutlineResultV1 =
        serde_json::from_value(hosted.project("delta.files.v1", &session, br#"{"outline":true}"#))
            .unwrap();
    outline.validate().unwrap();
    assert_eq!(outline.nodes.len(), 1);
    let _: Page = projected(&hosted, &session, "delta.metadata.v1", json!({}));
    for request in [
        json!({"section":"schema"}),
        json!({"section":"log","version":0}),
        json!({"section":"log","version":1}),
        json!({"section":"stats","file":0}),
    ] {
        projected(&hosted, &session, "delta.raw.v1", request);
    }
    for request in [
        json!({"section":"schema","offset":1}),
        json!({"section":"log","version":999}),
        json!({"section":"stats","file":999}),
    ] {
        let error = hosted
            .workbench
            .project_retained(
                "delta.raw.v1",
                &session,
                PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(error.operation_failure.unwrap().code, "invalidWindow");
    }
    assert!(hosted.connection.is_live());
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while row_source_tests::source_descriptor_count::<16>(&source.root) != 0
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        row_source_tests::source_descriptor_count::<16>(&source.root),
        0,
        "metadata/source descriptors drain before Worker shutdown"
    );
}

#[test]
fn delta_source_revision_binds_the_recipe_without_per_open_authority_or_clock_nonces() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let revision = |request_id| {
        let (_, bytes) = open_table(&hosted, &source.root, request_id, b"{}").unwrap();
        let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
        open.validate().unwrap();
        open.overview.source_revision
    };
    let first = revision("revision-first");
    assert_eq!(revision("revision-second"), first);
    let original = std::fs::read_to_string(source.log(0)).unwrap();
    let changed = original.replace("\"WRITE\"", "\"APPEND\"");
    assert_ne!(changed, original);
    std::fs::write(source.log(0), changed).unwrap();
    assert_ne!(revision("revision-changed-log"), first);
}

#[test]
fn delta_retained_projections_need_no_source_io_after_the_log_changes_or_disappears() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let (session, _) = source.open(&hosted);
    let requests = [
        ("delta.schema.v1", json!({})),
        ("delta.history.v1", json!({})),
        ("delta.files.v1", json!({})),
        ("delta.files.v1", json!({"file":0})),
        ("delta.metadata.v1", json!({})),
        ("delta.raw.v1", json!({"section":"log","version":1})),
    ];
    let before = requests
        .iter()
        .map(|(op, r)| hosted.project(op, &session, &serde_json::to_vec(r).unwrap()))
        .collect::<Vec<_>>();
    std::fs::write(source.log(0), b"changed").unwrap();
    std::fs::remove_dir_all(source.root.join("_delta_log")).unwrap();
    for ((op, r), expected) in requests.iter().zip(before) {
        assert_eq!(
            hosted.project(op, &session, &serde_json::to_vec(r).unwrap()),
            expected
        );
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
fn delta_open_refuses_checkpoint_dependent_or_incomplete_history_without_fallback() {
    for checkpoint in [false, true] {
        let source = Source::new();
        std::fs::remove_file(source.log(0)).unwrap();
        if checkpoint {
            std::fs::write(
                source
                    .root
                    .join("_delta_log/00000000000000000001.checkpoint.parquet"),
                b"",
            )
            .unwrap();
        }
        let hosted = HostedPlugin::start("delta");
        let failed = open_table(&hosted, &source.root, "refused-history", b"{}").unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("deltaInvalidMetadata")
        );
        assert!(failed.result.is_none());
    }
}
#[test]
fn delta_open_distinguishes_budgets_unsupported_actions_and_json_syntax() {
    for (content, expected) in [
        (vec![b' '; 1024 * 1024 + 1], "deltaBudgetExceeded"),
        (b"{\"futureAction\":{}}\n".to_vec(), "deltaUnsupported"),
        (b"{\"add\":{]".to_vec(), "deltaInvalidMetadata"),
    ] {
        let source = Source::new();
        std::fs::write(source.log(1), content).unwrap();
        let hosted = HostedPlugin::start("delta");
        let failed = open_table(&hosted, &source.root, "refused-source", b"{}").unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(failure_code(&failed).as_deref(), Some(expected));
        assert!(failed.result.is_none());
    }
}
#[test]
fn delta_open_preserves_native_source_failures_instead_of_calling_them_json_errors() {
    let source = Source::new();
    std::fs::remove_file(source.log(0)).unwrap();
    std::os::unix::fs::symlink(
        source.root.join("region=east/part-00000.parquet"),
        source.log(0),
    )
    .unwrap();
    let hosted = HostedPlugin::start("delta");
    let failed = open_table(&hosted, &source.root, "refused-symlink", b"{}").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
}

#[test]
fn delta_open_rejects_unadmitted_version_selection_and_nonobject_requests() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    for (id, request) in [
        ("version-is-not-admitted", br#"{"version":0}"#.as_slice()),
        ("null-is-not-an-object", b"null".as_slice()),
        ("array-is-not-an-object", b"[]".as_slice()),
    ] {
        let failed = open_table(&hosted, &source.root, id, request).unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("privateSchemaMismatch")
        );
        assert!(failed.result.is_none());
    }
}

/// Gate before delegating to the real adapter so cancellation is deterministic
/// without substituting metadata or inventing a production source factory.
struct BeforeCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    entered: std::sync::mpsc::SyncSender<()>,
    first: AtomicBool,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for BeforeCapture {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        if self.first.swap(false, Ordering::Relaxed) {
            self.entered.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                context.is_cancelled(),
                "the Host must cancel the gated Open"
            );
        }
        self.inner.execute(job, context)
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(
        &self,
        revision: &str,
    ) -> Result<(), prisena_format_worker_runtime::AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
#[test]
fn delta_checkpoint_open_honors_host_cancellation_then_retries_real_capture() {
    let source = checkpoint_fixtures::source(checkpoint_fixtures::Topology::JsonSidecar, true);
    let (entered, receiver) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("delta", move |inner| {
        Arc::new(BeforeCapture {
            inner,
            entered,
            first: AtomicBool::new(true),
        })
    });
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            "cancel-delta",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "cancel-delta".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    let canceled = hosted.wait_terminal(&job);
    assert_eq!(state(&canceled), JobState::Canceled, "{canceled:?}");
    assert!(canceled.result.is_none());
    let (session, _) = open_table(&hosted, &source.root, "retry-after-cancel", b"{}").unwrap();
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
#[ignore = "creates a persistent, create-new disposable Delta table for native smoke"]
fn write_disposable_delta_fixture() {
    let mut source = Source::new();
    eprintln!(
        "PRISENA_DELTA_FIXTURE {}",
        json!({"root":source.root,"selectedVersion":1,"activeFiles":1,"jsonCommits":2,"capturedLogBytes":source.log_bytes(),"declaredPhysicalRecords":3,"dataPayloadsAdmitted":false})
    );
    source.cleanup = None;
}

/// Stop after the real native Open has independently sealed and published S,
/// before the shared Runtime can accept its result. No source/Job constructor
/// or production failure hook is added for this cleanup regression.
struct AfterCoveredCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    admission: Arc<prisena_plugin_sdk::session_admission::SessionAdmission>,
    first: AtomicBool,
    entered: std::sync::mpsc::SyncSender<prisena_format_worker_runtime::AdapterReadPolicy>,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for AfterCoveredCapture {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        let policy = job.read_policy;
        let before = self.admission.retained_headroom(policy)?;
        let result = self.inner.execute(job, context.clone())?;
        if self.first.swap(false, Ordering::AcqRel) {
            let after = self.admission.retained_headroom(policy)?;
            assert!(
                after < before,
                "the actual native covered Session owns its original bill"
            );
            self.entered.send(policy).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(context.is_cancelled());
        }
        Ok(result)
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
}

#[test]
fn real_delta_covered_open_cancel_after_seal_reclaims_original_admission_and_retries() {
    let source = Source::new();
    let admission = Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default());
    let actual_admission = admission.clone();
    let (entered, observe) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("delta", move |_unused_default| {
        let compiled = crate::plugin_factories::COMPILED
            .iter()
            .find(|p| p.manifest.id == "delta")
            .unwrap();
        Arc::new(AfterCoveredCapture {
            inner: (compiled.create)(actual_admission.clone()),
            admission: actual_admission,
            first: AtomicBool::new(true),
            entered,
        })
    });
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            "covered-post-seal-cancel",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "covered-post-seal-cancel".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let policy = observe.recv_timeout(Duration::from_secs(10)).unwrap();
    let full = policy.process_retained_mib * 1024 * 1024;
    assert!(admission.retained_headroom(policy).unwrap() < full);
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while admission.retained_headroom(policy).unwrap() != full && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        full,
        "orphan cleanup releases the one original covered Session bill"
    );
    let (session, document) =
        open_table(&hosted, &source.root, "covered-native-retry", b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&document).unwrap();
    assert!(
        document.overview.query_tables.is_empty(),
        "CDF and child tables remain unregistered"
    );
    assert!(admission.retained_headroom(policy).unwrap() < full);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while admission.retained_headroom(policy).unwrap() != full && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(admission.retained_headroom(policy).unwrap(), full);
}

pub(super) fn ordinary_source_descriptors(root: &Path) -> usize {
    row_source_tests::source_descriptor_count::<64>(root)
}

#[cfg(all(feature = "query", target_os = "macos"))]
#[path = "delta_spawned_rows_tests.rs"]
mod spawned_rows;

#[test]
#[ignore = "exports the existing601-row ordinary writer to explicit create-new TMP root"]
fn export_ordinary_delta_rows_for_native_acceptance() {
    let source = Source::new();
    let root = source.root.join("ordinary-native-export");
    ordinary_fixture::fixture(&root, "normal");
    super::fixture_export::export(
        &root,
        "PRISENA_DELTA_ROWS_EXPORT_ROOT",
        "delta",
        &["_delta_log/00000000000000000000.json", "part.parquet"],
        json!({"selectedVersion":0,"expectedRows":601,"expectedSumId":180300,"schema":["id","label","payload","enabled","narrow","region"]}),
    ).unwrap();
}
