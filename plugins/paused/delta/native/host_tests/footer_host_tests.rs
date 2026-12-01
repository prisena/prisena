//! Real generated Delta factory, held descriptors and actual LocalLiveRead Job.
//! No fixture provider/C, replacement Task/P, source executor or read fallback.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use datafusion::parquet::file::properties::WriterProperties;
use prisena_core::{FormatJobTarget, PrivateFormatPayload};
use prisena_format_plugin_contract::{
    PlatformIdentity,
    grpc_wire::{JobState, OwnerReference},
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    RetainedProjectionRequest,
};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Value};
use prisena_plugin_harness::state;
use prisena_plugin_sdk::{
    adapter::{
        DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryTable,
        QueryTableRequest,
    },
    catalog::AdapterContribution,
};
use serde_json::{Value as Json, json};

use super::fixtures::{COMMIT_TIME, Source, ndjson, open_table};
use crate::host_query_tests::plugin_test_support::HostedPlugin;

#[derive(Default)]
struct Observed {
    local: Mutex<
        Vec<(
            LocalExecutionHandle,
            std::sync::Weak<datafusion::execution::TaskContext>,
        )>,
    >,
    payloads: Mutex<Vec<prisena_format_worker_runtime::AdapterPayload>>,
    retain_payload: AtomicBool,
    pause: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}
struct Observe {
    inner: Arc<dyn DefaultFormatAdapter>,
    observed: Arc<Observed>,
}
impl DefaultFormatAdapter for Observe {
    fn contribution(&self, p: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(p)
    }
    fn execute(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(j, c)
    }
    fn project_retained(
        &self,
        r: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(r)
    }
    fn local_live_read_profile(&self, k: &str) -> Option<LocalLiveReadProfile> {
        self.inner.local_live_read_profile(k)
    }
    fn execute_local_live_read(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
        a: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        assert_eq!(j.operation_key, "delta.physical.v1");
        assert!(j.local_execution.as_ref().unwrap().belongs_to(
            &j.job_id,
            &j.worker_group_id,
            &j.process_epoch
        ));
        self.observed.local.lock().unwrap().push((
            j.local_execution.as_ref().unwrap().clone(),
            Arc::downgrade(a.task_context),
        ));
        if let Some((entered, released)) = self.observed.pause.lock().unwrap().take() {
            entered.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        let result = self.inner.execute_local_live_read(j, c, a);
        if let Ok(result) = &result
            && self.observed.retain_payload.load(Ordering::Acquire)
        {
            self.observed
                .payloads
                .lock()
                .unwrap()
                .push(result.private_result.clone());
        }
        result
    }
    fn table_provider(
        &self,
        id: &str,
        r: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.inner.table_provider(id, r)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
}
fn hosted() -> (HostedPlugin, Arc<Observed>) {
    let observed = Arc::new(Observed::default());
    let copy = observed.clone();
    (
        HostedPlugin::start_with_adapter("delta", move |inner| {
            Arc::new(Observe {
                inner,
                observed: copy,
            })
        }),
        observed,
    )
}
fn zero(observed: &Observed) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if observed.local.lock().unwrap().iter().all(|(a, t)| {
            a.usage().reserved == 0
                && a.usage().registrations == 0
                && !a.usage().fault
                && t.upgrade().is_none()
        }) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "actual P/Task/account not retired"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn fixture(root: &Path) {
    use datafusion::parquet::{
        basic::Compression,
        data_type::{ByteArray, ByteArrayType, Int64Type},
        file::{properties::EnabledStatistics, writer::SerializedFileWriter},
        schema::parser::parse_message_type,
    };
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    // Physical names and IDs deliberately differ from the table's logical names.
    // Footer inspection must not construct the logical Delta provider to work.
    let schema=Arc::new(parse_message_type("message physical_source { REQUIRED INT64 original_physical_id = 91; OPTIONAL BINARY original_physical_name (STRING) = 92; }").unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_created_by("real-held-footer-writer".to_owned())
            .set_dictionary_enabled(false)
            .set_compression(Compression::UNCOMPRESSED)
            .set_statistics_enabled(EnabledStatistics::Chunk)
            .set_offset_index_disabled(true)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, props).unwrap();
    for values in [&[10i64, 20, 30][..], &[40, 50][..]] {
        let mut group = writer.next_row_group().unwrap();
        let mut id = group.next_column().unwrap().unwrap();
        id.typed::<Int64Type>()
            .write_batch(values, None, None)
            .unwrap();
        id.close().unwrap();
        let data = vec![ByteArray::from("source physical"); values.len()];
        let definitions = vec![1; values.len()];
        let mut name = group.next_column().unwrap().unwrap();
        name.typed::<ByteArrayType>()
            .write_batch(&data, Some(&definitions), None)
            .unwrap();
        name.close().unwrap();
        group.close().unwrap();
    }
    let metadata = writer.close().unwrap();
    assert_eq!(metadata.num_row_groups(), 2);
    assert!(metadata.row_group(0).column(0).statistics().is_some());
    std::fs::write(root.join("part.parquet"), &bytes).unwrap();
    let schema=json!({"type":"struct","fields":[{"name":"logical_id","type":"long","nullable":false,"metadata":{}},{"name":"logical_name","type":"string","nullable":true,"metadata":{}}]}).to_string();
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"11111111-2222-4333-8444-555555555555","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":[],"configuration":{}}}),
        json!({"add":{"path":"part.parquet","size":bytes.len(),"modificationTime":COMMIT_TIME,"dataChange":true,"partitionValues":{}}}),
    ];
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        ndjson(&actions),
    )
    .unwrap();
}
fn request(revision: &str, section: &str, group: Option<u32>) -> Json {
    json!({"activeFile":0,"section":section,"rowGroup":group,"offset":0,"revision":revision})
}
fn page(
    h: &HostedPlugin,
    session: &str,
    revision: &str,
    section: &str,
    group: Option<u32>,
) -> DocumentPageResultV1 {
    let bytes = h
        .live_read(
            "delta.physical.v1",
            session,
            request(revision, section, group),
        )
        .unwrap();
    let page: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    page.validate().unwrap();
    page
}
fn value<'p>(page: &'p DocumentPageResultV1, label: &str) -> &'p Value {
    page.page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues { rows, .. } => {
                rows.iter().find(|r| r.label == label).map(|r| &r.value)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing actual footer {label}"))
}
fn read_bytes(page: &DocumentPageResultV1, label: &str) -> u64 {
    match value(page, label) {
        Value::Bytes { value, .. } => *value,
        other => panic!("{label} is {other:?}"),
    }
}
fn release(h: &HostedPlugin, session: &str, root: &Path) {
    assert!(
        h.workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while super::row_source_tests::source_descriptor_count::<64>(root) != 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn delta_generated_held_footer_physical_names_groups_statistics_metadata_only_and_source_free_last_alias()
 {
    let source = Source::new();
    let root = source.root.join("physical-footer");
    fixture(&root);
    let (h, o) = hosted();
    let (session, bytes) = open_table(&h, &root, "footer-source", b"{}").unwrap();
    let opened: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    opened.validate().unwrap();
    let revision = &opened.overview.source_revision;
    let nav = opened.document.pages[0]
        .actions
        .iter()
        .find_map(|v| match v {
            Value::Link {
                target: prisena_model::document::LinkTarget::DeferredPage { page },
                ..
            } if page.load.function_id == "delta.physical" => Some(&page.load),
            _ => None,
        })
        .expect("only Bound active Add navigation is installed");
    assert_eq!(nav.request["activeFile"], 0);
    assert_eq!(nav.request["revision"], *revision);
    let before = super::row_source_tests::source_descriptor_count::<64>(&root);
    assert!(before > 0);
    let overview = page(&h, &session, revision, "file", None);
    assert_eq!(value(&overview, "Rows"), &Value::count(5));
    assert!(matches!(value(&overview, "Row Groups"), Value::Link { label, .. } if label == "2"));
    assert!(read_bytes(&overview, "Metadata bytes read") > 0);
    assert_eq!(read_bytes(&overview, "Data bytes read"), 0);
    let schema = page(&h, &session, revision, "schema", None);
    let text = serde_json::to_string(&schema).unwrap();
    assert!(
        text.contains("original_physical_id")
            && text.contains("original_physical_name")
            && text.contains("91")
            && text.contains("92")
    );
    assert!(!text.contains("logical_id"));
    let groups = page(&h, &session, revision, "rowGroups", None);
    assert!(
        serde_json::to_string(&groups)
            .unwrap()
            .contains("Row Group #1")
    );
    o.retain_payload.store(true, Ordering::Release);
    let columns = page(&h, &session, revision, "rowGroup", Some(1));
    let text = serde_json::to_string(&columns).unwrap();
    assert!(text.contains("Column Chunks") && text.contains("Data offset"));
    assert_eq!(read_bytes(&columns, "Data bytes read"), 0);
    let bytes = h
        .live_read(
            "delta.physical.v1",
            &session,
            json!({"activeFile":0,"section":"columnChunk","rowGroup":1,"column":0,"offset":0,"revision":revision}),
        )
        .unwrap();
    let chunk: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    chunk.validate().unwrap();
    let text = serde_json::to_string(&chunk).unwrap();
    assert!(text.contains("Statistics are not captured") && text.contains("Data Page offset"));
    assert_eq!(read_bytes(&chunk, "Data bytes read"), 0);
    zero(&o);
    assert_eq!(
        super::row_source_tests::source_descriptor_count::<64>(&root),
        before,
        "footer creates no source FD"
    );
    // The real nominal encoded carrier, not just a copied Vec, survives source
    // Session release and native P/account retirement. It owns no held input.
    let aliases = o.payloads.lock().unwrap().clone();
    assert!(!aliases.is_empty());
    release(&h, &session, &root);
    zero(&o);
    for payload in &aliases {
        let parsed: DocumentPageResultV1 = serde_json::from_slice(payload.as_slice()).unwrap();
        parsed.validate().unwrap();
    }
    drop(aliases);
    o.payloads.lock().unwrap().clear();
    assert!(h.connection.is_live());
}
#[test]
fn delta_generated_held_footer_refuses_unknown_foreign_revision_bad_window_and_recovers_same_host()
{
    let source = Source::new();
    let a = source.root.join("a");
    let b = source.root.join("b");
    fixture(&a);
    fixture(&b);
    let (h, o) = hosted();
    let (sa, ba) = open_table(&h, &a, "footer-a", b"{}").unwrap();
    let (sb, bb) = open_table(&h, &b, "footer-b", b"{}").unwrap();
    let da: OpenDocumentResultV1 = serde_json::from_slice(&ba).unwrap();
    let db: OpenDocumentResultV1 = serde_json::from_slice(&bb).unwrap();
    assert_ne!(da.overview.source_revision, db.overview.source_revision);
    for mut bad in [
        request(&da.overview.source_revision, "file", None),
        request("foreign-revision", "file", None),
        request(&da.overview.source_revision, "schema", None),
        request(&da.overview.source_revision, "rowGroup", Some(99)),
        request(&da.overview.source_revision, "pages", None),
        // The earlier section names are not this request's.
        request(&da.overview.source_revision, "overview", None),
        request(&da.overview.source_revision, "columns", Some(0)),
        request(&da.overview.source_revision, "bytes", None),
        request(&da.overview.source_revision, "physicalPreview", None),
    ] {
        if bad["revision"] == da.overview.source_revision && bad["section"] == "file" {
            bad["activeFile"] = 99.into();
        }
        if bad["section"] == "schema" {
            bad["offset"] = 1.into();
        }
        let unavailable_mode = matches!(
            bad["section"].as_str(),
            Some("pages" | "bytes" | "physicalPreview" | "overview" | "columns")
        );
        let failed = h.live_read("delta.physical.v1", &sa, bad).unwrap_err();
        if unavailable_mode {
            assert_eq!(
                failed.failure.as_ref().unwrap().code.as_deref(),
                Some("privateSchemaMismatch")
            );
        }
        assert_eq!(state(&failed), JobState::Failed);
        assert!(failed.result.is_none());
        zero(&o);
        assert!(h.connection.is_live());
        page(&h, &sa, &da.overview.source_revision, "file", None);
        zero(&o);
    }
    assert!(
        h.live_read(
            "delta.physical.v1",
            &sb,
            request(&da.overview.source_revision, "file", None)
        )
        .is_err()
    );
    zero(&o);
    page(&h, &sb, &db.overview.source_revision, "file", None);
    zero(&o);
    o.payloads.lock().unwrap().clear();
    release(&h, &sa, &a);
    release(&h, &sb, &b);
    let expired = h.workbench.submit_job(
        "delta.physical.v1",
        &FormatJobTarget::Session { session_handle: sa },
        PrivateFormatPayload::new(
            serde_json::to_vec(&request(&da.overview.source_revision, "file", None)).unwrap(),
        )
        .unwrap(),
        HostedPlugin::policy(),
    );
    assert!(
        expired.is_err(),
        "released Session cannot reacquire a source"
    );
}

#[test]
fn delta_generated_held_footer_cancel_drains_actual_account_then_same_session_recovers() {
    let source = Source::new();
    let root = source.root.join("cancel-footer");
    fixture(&root);
    let (h, o) = hosted();
    let (session, bytes) = open_table(&h, &root, "footer-cancel", b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    let (tx, entered) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *o.pause.lock().unwrap() = Some((tx, release_rx));
    let id = h
        .workbench
        .submit_job(
            "delta.physical.v1",
            &FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(&request(&document.overview.source_revision, "file", None))
                    .unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    h.workbench.cancel_job(&id).unwrap();
    release_tx.send(()).unwrap();
    let canceled = h.wait_terminal(&id);
    assert_eq!(state(&canceled), JobState::Canceled);
    assert!(canceled.result.is_none());
    zero(&o);
    page(
        &h,
        &session,
        &document.overview.source_revision,
        "file",
        None,
    );
    zero(&o);
    o.payloads.lock().unwrap().clear();
    release(&h, &session, &root);
    assert!(h.connection.is_live());
}
#[test]
fn delta_real_held_footer_mutation_after_actual_metadata_read_fails_final_required_then_recovers() {
    let source = Source::new();
    let root = source.root.join("final-footer");
    fixture(&root);
    let data = root.join("part.parquet");
    let original = std::fs::read(&data).unwrap();
    let seen = Arc::new(AtomicBool::new(false));
    let once = Arc::new(AtomicBool::new(false));
    let seen_cb = seen.clone();
    let once_cb = once.clone();
    let data_cb = data.clone();
    let observed = Arc::new(Observed::default());
    let o = observed.clone();
    let h = HostedPlugin::start_with_adapter("delta", move |_normal| {
        let inner = prisena_plugin_delta::create_footer_observer_probe(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            Arc::new(move |snapshot| {
                assert!(snapshot.metadata_delivered > 0);
                assert_eq!(snapshot.data_delivered, 0);
                seen_cb.store(true, Ordering::Release);
                if !once_cb.swap(true, Ordering::AcqRel) {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(&data_cb)
                        .unwrap()
                        .set_len(std::fs::metadata(&data_cb).unwrap().len() + 1)
                        .unwrap();
                }
                Ok(())
            }),
        );
        Arc::new(Observe { inner, observed: o })
    });
    let (session, bytes) = open_table(&h, &root, "footer-final-source", b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    let failed = h
        .live_read(
            "delta.physical.v1",
            &session,
            request(&document.overview.source_revision, "file", None),
        )
        .unwrap_err();
    assert!(
        seen.load(Ordering::Acquire),
        "the actual post-footer observer ran"
    );
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    assert_eq!(
        failed.failure.as_ref().unwrap().code.as_deref(),
        Some("sourceChanged")
    );
    zero(&observed);
    release(&h, &session, &root);
    std::fs::write(&data, &original).unwrap();
    let (session, bytes) = open_table(&h, &root, "footer-final-recovery", b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    page(
        &h,
        &session,
        &document.overview.source_revision,
        "file",
        None,
    );
    zero(&observed);
    observed.payloads.lock().unwrap().clear();
    release(&h, &session, &root);
    assert!(h.connection.is_live());
}

#[test]
fn delta_held_footer_pages_keep_their_reads_within_the_page_action_bound() {
    let source = Source::new();
    let root = source.root.join("three-held-adds");
    super::ordinary_fixture::fixture(&root, "normal");
    // Two more Adds of the same bytes: three held data files of ten Row Groups.
    let log = root.join("_delta_log/00000000000000000000.json");
    let mut text = std::fs::read_to_string(&log).unwrap();
    let add = text
        .lines()
        .find(|line| line.contains("\"add\""))
        .unwrap()
        .to_owned();
    for n in 1..3 {
        std::fs::copy(
            root.join("part.parquet"),
            root.join(format!("part-{n}.parquet")),
        )
        .unwrap();
        text.push_str(&add.replace("part.parquet", &format!("part-{n}.parquet")));
        text.push('\n');
    }
    std::fs::write(&log, text).unwrap();
    let (h, _o) = hosted();
    let (session, bytes) = open_table(&h, &root, "footer-actions", b"{}").unwrap();
    let opened: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    let revision = &opened.overview.source_revision;
    let request = |file: u32,
                   section: &str,
                   group: Option<u32>,
                   column: Option<u32>,
                   offset: u32| {
        json!({"activeFile":file,"section":section,"rowGroup":group,"column":column,"offset":offset,"revision":revision})
    };
    let read = |file: u32, section: &str, group: Option<u32>, column: Option<u32>, offset: u32| {
        let bytes = h
            .live_read(
                "delta.physical.v1",
                &session,
                request(file, section, group, column, offset),
            )
            .unwrap_or_else(|snapshot| panic!("{file} {section} {offset}: {:?}", snapshot.failure));
        let page: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
        page.validate().unwrap();
        page.page
            .actions
            .iter()
            .map(|value| match value {
                Value::Link { label, .. } => label.clone(),
                _ => panic!("a page action is a link"),
            })
            .collect::<Vec<_>>()
    };
    // Each data file page leads back to its Add's page first (D21), then to
    // the held Adds beside it.
    assert_eq!(
        read(0, "file", None, None, 0),
        ["Declared Add", "Next held Add"]
    );
    assert_eq!(
        read(1, "file", None, None, 0),
        ["Declared Add", "Previous held Add", "Next held Add"]
    );
    assert_eq!(
        read(2, "file", None, None, 0),
        ["Declared Add", "Previous held Add"]
    );
    // The Files listing opens each held file's footer, and so does the
    // file's own page first; the footer page's way back is that page (D21).
    let listing: DocumentPageResultV1 =
        serde_json::from_value(h.project("delta.files.v1", &session, b"{}")).unwrap();
    let Some(Block::Table { columns, rows, .. }) = listing
        .page
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("the Files listing")
    };
    assert_eq!(columns.last().map(|c| c.label.as_str()), Some("Footer"));
    for (n, row) in rows.iter().enumerate() {
        let Some(Value::Link {
            target: prisena_model::document::LinkTarget::DeferredPage { page: footer },
            ..
        }) = row.last()
        else {
            panic!("held file {n} links its footer")
        };
        assert_eq!(footer.load.request["activeFile"], json!(n));
        let request = serde_json::to_vec(&json!({ "file": n })).unwrap();
        let own: DocumentPageResultV1 =
            serde_json::from_value(h.project("delta.files.v1", &session, &request)).unwrap();
        assert_eq!(own.page.actions.first(), row.last());
        assert_eq!(own.page.id, format!("file-{n}"));
    }
    // Every lower page leads back to the held Add's data file page, named by
    // its file. Ten Row Groups fit one window of 32; a window off that grid
    // names no page.
    let back = read(1, "schema", None, None, 0);
    assert_eq!(back.len(), 1);
    assert!(back[0].starts_with("part-") && back[0].ends_with(".parquet"));
    let back = back[0].as_str();
    assert_eq!(read(1, "rowGroups", None, None, 0), [back]);
    assert!(
        h.live_read(
            "delta.physical.v1",
            &session,
            request(1, "rowGroups", None, None, 8)
        )
        .is_err()
    );
    assert_eq!(read(1, "rowGroup", Some(9), None, 0), [back, "Row Groups"]);
    let chunk = read(1, "columnChunk", Some(9), Some(0), 0);
    assert_eq!(chunk[..2], [back, "Row Group #9"]);
    assert!(chunk.len() <= prisena_model::document::MAX_PAGE_TAGS);
    release(&h, &session, &root);
}
