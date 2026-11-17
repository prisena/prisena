//! Disposable Hudi sources and Host assertions shared with process probes.
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(feature = "query"))]
use prisena_core::SelectedHostErrorCode;
use prisena_core::{
    FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, SessionReferenceKind,
};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, LinkTarget, OpenDocumentResultV1, Page, Value,
};
use prisena_plugin_harness::state;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

pub(crate) const MEMBER: &str = ".hoodie/hoodie.properties";
pub(crate) const SOURCE: &[u8] =
    include_bytes!("../../../../../test-data/hudi-properties-only/.hoodie/hoodie.properties");
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
static NEXT_GATE_RECORDING: AtomicU64 = AtomicU64::new(1);

/// Optional Host-side test recording of payloads already fetched and settled.
/// The explicit output directory is separate from every table namespace.
/// Nothing is written, fetched or reconstructed when the opt-in is absent.
pub(crate) struct GateRecording(PathBuf);
impl GateRecording {
    pub(crate) fn begin(kind: &'static str) -> Option<Self> {
        let root = PathBuf::from(std::env::var_os("PRISENA_HUDI_GATE_RECORDINGS")?);
        assert!(matches!(kind, "open" | "preview" | "query"));
        let metadata = std::fs::symlink_metadata(&root).unwrap();
        assert!(metadata.is_dir() && !metadata.file_type().is_symlink());
        let sequence = NEXT_GATE_RECORDING
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .expect("finite gate recording sequence");
        let directory = root.join(format!("{sequence:04}-{kind}"));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        Some(Self(directory))
    }
    pub(crate) fn write(&self, name: &'static str, bytes: &[u8]) {
        use std::io::Write;
        assert!(matches!(
            name,
            "open.json"
                | "rows.bin"
                | "query-run.bin"
                | "query-envelope.decoded.json"
                | "query-evidence.bin"
                | "query.sql"
                | "host-job.txt"
                | "host-session.txt"
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.0.join(name))
            .unwrap();
        file.write_all(bytes).unwrap();
        file.sync_all().unwrap();
    }
}

pub(crate) struct Source {
    pub(crate) root: PathBuf,
}
impl Source {
    pub(crate) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-hudi-host-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_SOURCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join(".hoodie")).unwrap();
        std::fs::write(root.join(MEMBER), SOURCE).unwrap();
        Self {
            root: root.canonicalize().unwrap(),
        }
    }
    pub(crate) fn properties(&self) -> PathBuf {
        self.root.join(MEMBER)
    }
    pub(crate) fn restore(&self) {
        let path = self.properties();
        if let Ok(metadata) = std::fs::symlink_metadata(&path) {
            if metadata.is_dir() {
                std::fs::remove_dir_all(&path).unwrap();
            } else {
                std::fs::remove_file(&path).unwrap();
            }
        }
        std::fs::write(path, SOURCE).unwrap();
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn submit(
    hosted: &HostedPlugin,
    selection: LocalSourceSelection<'_>,
    id: &str,
    payload: &[u8],
) -> String {
    hosted
        .workbench
        .accept_local_source("hudi.open.v1", id, selection)
        .unwrap();
    hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(payload.to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}

fn claim(hosted: &HostedPlugin, job: &str) -> (String, Vec<u8>, OpenDocumentResultV1) {
    let terminal = hosted.wait_terminal(job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
    let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    assert!(result.generation_result.is_none());
    let fetched = hosted.workbench.ownership_snapshot();
    assert_eq!(fetched.fetched_result_count, 1);
    assert_eq!(
        fetched.fetched_result_bytes,
        result.private_result.len() as u64
    );
    let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let settled = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (settled.fetched_result_count, settled.fetched_result_bytes),
        (0, 0)
    );
    assert!(hosted.workbench.job_worker(job).is_none());
    if let Some(recording) = GateRecording::begin("open") {
        recording.write("open.json", &result.private_result);
        recording.write("host-job.txt", job.as_bytes());
        recording.write("host-session.txt", session.as_bytes());
    }
    (session, result.private_result, open)
}

pub(crate) fn open(
    hosted: &HostedPlugin,
    source: &Source,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    let job = submit(
        hosted,
        LocalSourceSelection::TableRoot(&source.root),
        id,
        b"{}",
    );
    let (session, _bytes, document) = claim(hosted, &job);
    (session, document)
}

pub(crate) fn failed(hosted: &HostedPlugin, job: &str, code: &str) {
    let terminal = hosted.wait_terminal(job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some(code),
        "{terminal:?}"
    );
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
    let worker = hosted.workbench.job_worker(job).unwrap();
    assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
    assert!(hosted.workbench.job_worker(job).is_none());
    let ownership = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            ownership.sessions,
            ownership.jobs,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0)
    );
}

pub(crate) fn page<'a>(open: &'a OpenDocumentResultV1, id: &str) -> &'a Page {
    open.document
        .pages
        .iter()
        .find(|page| page.id == id)
        .unwrap()
}
pub(crate) fn fact<'a>(page: &'a Page, label: &str) -> &'a Value {
    page.blocks
        .iter()
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|row| row.label == label)
        .map(|row| &row.value)
        .unwrap()
}
/// Whether a captured active timeline is the landing page's linked figure.
pub(super) fn active_timeline(open: &OpenDocumentResultV1) -> bool {
    matches!(
        fact(page(open, "overview"), "Completed instants"),
        Value::Link { .. }
    )
}
pub(super) fn property_rows(open: &OpenDocumentResultV1) -> Vec<&Vec<Value>> {
    open.document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("properties-"))
        .flat_map(|page| page.blocks.iter())
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect()
}
pub(crate) fn matching_properties<'a>(
    open: &'a OpenDocumentResultV1,
    key: &str,
) -> Vec<&'a Vec<Value>> {
    property_rows(open)
        .into_iter()
        .filter(|row| row[0] == Value::text(key))
        .collect()
}
fn decode_hex(hex: &str) -> Vec<u8> {
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}
pub(crate) fn raw_bytes(open: &OpenDocumentResultV1) -> Vec<u8> {
    let mut bytes = Vec::new();
    for page in open
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("raw-"))
    {
        // A window reads once as its bytes, and once as its text when its
        // bytes decode as such (D25).
        let code = page.blocks.iter().find_map(|block| match block {
            Block::Code {
                text,
                provenance: Some(BlockProvenance::SourceArtifact),
                ..
            } => Some(text),
            _ => None,
        });
        let views = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Bytes {
                    views,
                    provenance: Some(BlockProvenance::SourceArtifact),
                    ..
                } => Some(views),
                _ => None,
            })
            .unwrap();
        assert_eq!(views.len(), 1);
        let view = &views[0];
        assert_eq!(view.file_offset, Some(bytes.len() as u64));
        assert!(view.length <= 8192);
        assert!(view.read.is_none());
        let window = decode_hex(view.first_window.as_deref().unwrap());
        assert_eq!(window.len() as u64, view.length);
        if let Some(text) = code {
            // Less only a character either edge of the window cuts.
            assert!(String::from_utf8_lossy(&window).contains(text.as_str()));
            assert!(text.len() + 6 >= window.len());
        }
        bytes.extend(window);
    }
    bytes
}
pub(crate) fn properties_fixture_scope(open: &OpenDocumentResultV1) {
    assert!(open.overview.file_size.is_none());
    assert!(open.overview.modified_at.is_none());
    assert!(open.overview.query_columns.is_empty());
    assert!(open.overview.query_tables.is_empty());
    let overview = serde_json::to_value(&open.overview).unwrap();
    assert!(overview.get("fileSize").is_none());
    assert!(overview.get("modifiedAt").is_none());
    let active = active_timeline(open);
    assert!(open.overview.source_revision.starts_with(if active {
        "hudi-metadata-sha256:"
    } else {
        "hudi-properties-sha256:"
    }));
    if active {
        assert_eq!(
            fact(page(open, "timeline-0"), "Captured canonical payloads"),
            &Value::count(0)
        );
        assert_eq!(
            fact(page(open, "timeline-0"), "Captured payload bytes"),
            &Value::bytes(0)
        );
    }
    assert!(matches!(
        fact(page(open, "overview"), "Snapshot"),
        Value::Absent { .. }
    ));
    assert!(matches!(
        fact(page(open, "overview"), "Checksum"),
        Value::Absent { .. }
    ));
    // Why rows are withheld leads the caveats, then what Open captured; the
    // landing page states them as the Open Attempt's and its Rows card says
    // why (D19).
    let [withheld, captured] = open.overview.warnings.as_slice() else {
        panic!("two caveats: {:?}", open.overview.warnings)
    };
    assert!(withheld.starts_with("Preview and Query are unavailable: "));
    assert_eq!(
        captured,
        if active {
            "Only the properties and the active timeline were read."
        } else {
            "Only hoodie.properties was read."
        }
    );
    let landing = page(open, "overview");
    assert!(landing.blocks.iter().any(|block| matches!(block,
        Block::Warnings { items, scope, tool: Some(BlockTool::Properties), .. }
            if *items == open.overview.warnings && scope.as_deref() == Some("Open Attempt"))));
    let reason = landing
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                title: Some(title),
                rows,
                tool: Some(BlockTool::Properties),
                ..
            } if title == "Rows" => rows.iter().find_map(|row| match &row.value {
                Value::Absent { reason } if row.label == "Preview and Query" => Some(reason),
                _ => None,
            }),
            _ => None,
        })
        .expect("the Rows card says why");
    assert_eq!(
        withheld,
        &prisena_plugin_sdk::document_support::withheld_caveat(
            "Preview and Query are unavailable",
            reason
        )
    );
    for page in &open.document.pages {
        assert!(
            page.blocks.iter().any(|block| matches!(
                block,
                Block::KeyValues { rows, tool: Some(BlockTool::Properties), .. } if !rows.is_empty()
            )),
            "inline page {} supplies actual facts to its routed Properties Tool",
            page.id
        );
        assert!(page.load.is_none());
        assert!(page.detail.is_none());
        // A window page's subject bar pages its windows, and nothing else.
        assert!(page.actions.iter().all(|action| matches!(
            action,
            Value::Link { label, target: LinkTarget::Page { .. }, .. }
                if label == "Previous window" || label == "Next window"
        )));
        for block in &page.blocks {
            match block {
                Block::Rows { .. } | Block::Custom { .. } => {
                    panic!("metadata Open acquired row/private UI authority")
                }
                Block::Table { more, previous, .. } => {
                    assert!(more.is_none());
                    assert!(previous.is_none());
                }
                Block::Bytes { views, .. } => assert!(views.iter().all(|view| view.read.is_none())),
                _ => {}
            }
        }
    }
}

// Open publishes a lazy row operation only for a nonempty Frozen recipe; it
// does not read Parquet/schema values or claim a row population in this block.
/// The Query hints a Hudi Open states (ADR-0234, D15): the three metadata
/// tables only beside admitted rows, and column hints only then, the five
/// stored meta columns first. Returns the declared columns after them.
pub(crate) fn hudi_query_hints(open: &OpenDocumentResultV1, admitted: bool) -> Vec<String> {
    let tables = open
        .overview
        .query_tables
        .iter()
        .map(|table| table.name.as_str())
        .collect::<Vec<_>>();
    let columns = &open.overview.query_columns;
    if !admitted {
        assert!(
            tables.is_empty() && columns.is_empty(),
            "{tables:?} {columns:?}"
        );
        return Vec::new();
    }
    assert_eq!(tables, ["timeline", "properties", "files"]);
    if columns.is_empty() {
        return Vec::new();
    }
    assert_eq!(
        columns[..5],
        [
            "_hoodie_commit_time",
            "_hoodie_commit_seqno",
            "_hoodie_record_key",
            "_hoodie_partition_path",
            "_hoodie_file_name"
        ]
    );
    columns[5..].to_vec()
}
pub(crate) fn hudi_preview_links(open: &OpenDocumentResultV1, nonempty_frozen: bool) {
    // The snapshot's read is `{}`; a COW file slice's names its ordinal, and
    // only that slice's page holds it (S6d2).
    let slice_read = |page: &Page| {
        page.id
            .strip_prefix("cow-slice-")
            .map(|n| serde_json::json!({ "slice": n.parse::<usize>().unwrap() }))
    };
    let mut snapshot_reads = 0;
    for page in &open.document.pages {
        for block in &page.blocks {
            let Block::Rows {
                operation,
                columns_hint,
                ..
            } = block
            else {
                continue;
            };
            assert_eq!(operation.function_id, "hudi.preview");
            match slice_read(page) {
                // A slice's rows state no columns, as a Parquet Row Group's.
                Some(request) => {
                    assert_eq!(operation.request, request);
                    assert!(columns_hint.is_none());
                }
                // The snapshot's rows name the `data` columns Open states,
                // and only those (D23).
                None => {
                    assert_eq!(operation.request, serde_json::json!({}));
                    assert_eq!(
                        columns_hint
                            .iter()
                            .flatten()
                            .map(|column| column.id.as_str())
                            .collect::<Vec<_>>(),
                        open.overview.query_columns
                    );
                    snapshot_reads += 1;
                }
            }
        }
    }
    assert_eq!(snapshot_reads, usize::from(nonempty_frozen));
    // The snapshot's rows are the landing page's, read by the Preview Tool,
    // and each page that offers them names that read on its subject bar.
    let landing = &open.document.pages[0];
    assert_eq!(
        landing
            .blocks
            .iter()
            .filter(
                |block| matches!(block, Block::Rows { .. }) && block.tool() == BlockTool::Preview
            )
            .count(),
        usize::from(nonempty_frozen)
    );
    let offers = |page: &Page, request: &serde_json::Value| {
        page.actions.iter().any(|action| match action {
            Value::Link {
                label,
                target: LinkTarget::Rows { operation },
                ..
            } => {
                label == "Preview data"
                    && operation.function_id == "hudi.preview"
                    && operation.request == *request
            }
            _ => false,
        })
    };
    let offering = open
        .document
        .pages
        .iter()
        .filter(|page| offers(page, &serde_json::json!({})))
        .map(|page| page.id.as_str())
        .collect::<Vec<_>>();
    let expected: &[&str] = if nonempty_frozen {
        &["overview", "cow-recipe"]
    } else {
        &[]
    };
    assert_eq!(offering, expected);
    // Each slice page offers its own rows from its subject bar.
    for page in &open.document.pages {
        if let Some(request) = slice_read(page) {
            assert!(offers(page, &request), "{}", page.id);
        }
    }
    // A nonempty frozen recipe's base files are the landing page's figure,
    // a way into the recipe that holds them.
    assert_eq!(
        matches!(fact(landing, "Base files"), Value::Link { .. }),
        nonempty_frozen
    );
}

// A retained metadata-only Session remains valid after an admitted row request
// fails. The failure is produced by the real binder, not a missing catalog op.
pub(crate) fn metadata_row_operations_refuse(hosted: &HostedPlugin, session: &str) {
    let finish = |job: &str| {
        let terminal = hosted.wait_terminal(job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("hudiCowRecipeUnavailable"),
            "{terminal:?}"
        );
        assert!(terminal.result.is_none());
        assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
        let worker = hosted.workbench.job_worker(job).unwrap();
        assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
        assert!(hosted.workbench.job_worker(job).is_none());
        assert!(hosted.workbench.session_presentation(session).is_ok());
        let ownership = hosted.workbench.ownership_snapshot();
        assert_eq!((ownership.jobs, ownership.fetched_result_bytes), (0, 0));
    };
    let preview = hosted
        .workbench
        .submit_job(
            "hudi.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(br#"{"request":{},"offset":0,"limit":1}"#.to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    finish(&preview);
    #[cfg(feature = "query")]
    {
        let query = hosted.submit_function_query("hudi.query", session, "SELECT * FROM data");
        finish(&query);
    }
    #[cfg(not(feature = "query"))]
    {
        let absent = hosted
            .workbench
            .submit_session_query(
                "hudi.query",
                session,
                PrivateFormatPayload::new(br#"{"sql":"SELECT * FROM data"}"#.to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap_err();
        assert_eq!(absent.code, SelectedHostErrorCode::UnknownOperation);
    }
}

/// Observe descriptors already held by this process, counting only the exact
/// disposable source inode. This establishes neither total OS FDs nor P/W zero.
pub(crate) fn descriptors(device: u64, inode: u64) -> usize {
    std::fs::read_dir("/dev/fd")
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            let Some(fd) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<i32>().ok())
            else {
                return false;
            };
            let mut observed = std::mem::MaybeUninit::<libc::stat>::uninit();
            if unsafe { libc::fstat(fd, observed.as_mut_ptr()) } != 0 {
                return false;
            }
            let observed = unsafe { observed.assume_init() };
            observed.st_dev as u128 == device as u128 && observed.st_ino as u128 == inode as u128
        })
        .count()
}
pub(crate) fn released(device: u64, inode: u64, expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let count = descriptors(device, inode);
        if count == expected {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "source inode still has {count} FDs; expected {expected}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
pub(crate) fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(hosted.workbench.session_presentation(session).is_err());
}

pub(crate) fn timeline_profile(source: &Source, version: u8, layout: u8) -> PathBuf {
    let mut bytes = SOURCE.to_vec();
    bytes.extend_from_slice(
        format!("hoodie.table.version={version}\nhoodie.timeline.layout.version={layout}\n")
            .as_bytes(),
    );
    std::fs::write(source.properties(), bytes).unwrap();
    let directory = source.root.join(if layout == 1 {
        ".hoodie"
    } else {
        ".hoodie/timeline"
    });
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

pub(crate) fn timeline_rows(open: &OpenDocumentResultV1) -> Vec<&Vec<Value>> {
    open.document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("timeline-") && !page.id.starts_with("timeline-raw-"))
        .flat_map(|page| &page.blocks)
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect()
}

pub(crate) fn timeline_payload(open: &OpenDocumentResultV1, ordinal: usize) -> Vec<u8> {
    let prefix = format!("timeline-raw-{ordinal}-");
    let pages = open
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with(&prefix))
        .collect::<Vec<_>>();
    assert!(
        !pages.is_empty(),
        "even a zero-byte captured member has an inline window"
    );
    let mut bytes = Vec::new();
    for page in pages {
        // A window reads once as its bytes, and once as its text when its
        // bytes decode as such (D25).
        let code = page.blocks.iter().find_map(|block| match block {
            Block::Code {
                text,
                provenance: Some(BlockProvenance::SourceArtifact),
                ..
            } => Some(text),
            _ => None,
        });
        let views = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Bytes {
                    views,
                    provenance: Some(BlockProvenance::SourceArtifact),
                    ..
                } => Some(views),
                _ => None,
            })
            .unwrap();
        assert_eq!(views.len(), 1);
        let view = &views[0];
        assert_eq!(view.file_offset, Some(bytes.len() as u64));
        assert!(view.length <= 8192);
        assert!(view.read.is_none());
        let decoded = decode_hex(view.first_window.as_deref().unwrap());
        assert_eq!(decoded.len() as u64, view.length);
        if let Some(text) = code {
            // Less only a character either edge of the window cuts.
            assert!(String::from_utf8_lossy(&decoded).contains(text.as_str()));
            assert!(text.len() + 6 >= decoded.len());
        }
        bytes.extend(decoded);
    }
    bytes
}

pub(crate) fn no_timeline_row_authority(open: &OpenDocumentResultV1) {
    assert!(open.overview.query_tables.is_empty() && open.overview.query_columns.is_empty());
    assert!(matches!(
        fact(page(open, "overview"), "Snapshot"),
        Value::Absent { .. }
    ));
    for page in &open.document.pages {
        assert!(page.load.is_none() && page.detail.is_none());
        // A window page's subject bar pages its windows; no page reads rows.
        assert!(page.actions.iter().all(|action| matches!(
            action,
            Value::Link { label, target: LinkTarget::Page { .. }, .. }
                if label == "Previous window" || label == "Next window"
        )));
        for block in &page.blocks {
            assert!(!matches!(block, Block::Rows { .. } | Block::Custom { .. }));
            if let Block::Bytes { views, .. } = block {
                assert!(views.iter().all(|view| view.read.is_none()));
            }
        }
    }
}
