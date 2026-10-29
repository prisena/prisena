//! Actual generated Hudi factory, runtime, Host and core Open over disposable
//! local properties and active-metadata inputs. The ignored spawned gate additionally
//! uses actual process supervision and Seatbelt. Native GUI remains separate.
use super::*;
use prisena_core::{SelectedHostErrorCode, SessionReferenceKind};
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, KeyValuesLayout, LinkTarget, OpenDocumentResultV1, Page,
    Value,
};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, symlink};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MEMBER: &str = ".hoodie/hoodie.properties";
const SOURCE: &[u8] =
    include_bytes!("../../../../test-data/hudi-properties-only/.hoodie/hoodie.properties");
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
static NEXT_GATE_RECORDING: AtomicU64 = AtomicU64::new(1);

/// Optional Host-side test recording of payloads already fetched and settled.
/// The explicit output directory is separate from every table namespace.
/// Nothing is written, fetched or reconstructed when the opt-in is absent.
struct GateRecording(PathBuf);
impl GateRecording {
    fn begin(kind: &'static str) -> Option<Self> {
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
    fn write(&self, name: &'static str, bytes: &[u8]) {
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

struct Source {
    root: PathBuf,
}
impl Source {
    fn new() -> Self {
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
    fn properties(&self) -> PathBuf {
        self.root.join(MEMBER)
    }
    fn restore(&self) {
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

fn submit(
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

fn open(hosted: &HostedPlugin, source: &Source, id: &str) -> (String, OpenDocumentResultV1) {
    let job = submit(
        hosted,
        LocalSourceSelection::TableRoot(&source.root),
        id,
        b"{}",
    );
    let (session, _bytes, document) = claim(hosted, &job);
    (session, document)
}

/// The tracked source of the Browser Mock recording: the timeline metadata of
/// the official hudi-rs v6 non-partitioned COW sample table.
pub(super) const COW_RECORDING_SOURCE: &str = "test-data/hudi-v6-cow";

/// The official hudi-rs v6 non-partitioned COW sample, assembled at the neutral
/// recording location from tracked inputs only: its timeline metadata
/// (`COW_RECORDING_SOURCE`) and its two base-file versions, restored to their
/// original names from their copies in
/// `crates/prisena-parquet-admission/checks/hudi_v6` after each is checked
/// against its recorded SHA-256, beside the empty archive namespace the sample
/// declares.
pub(super) fn cow_recording_root() -> PathBuf {
    use sha2::{Digest, Sha256};
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = super::neutral_recording_root("hudi-v6-cow");
    let hoodie = root.join(".hoodie");
    std::fs::create_dir_all(hoodie.join("archived")).unwrap();
    super::copy_recording_tree(
        &repository.join(COW_RECORDING_SOURCE).join(".hoodie"),
        &hoodie,
    );
    let base = repository.join("crates/prisena-parquet-admission/checks/hudi_v6");
    let provenance: serde_json::Value =
        serde_json::from_slice(&std::fs::read(base.join("FIXTURE_PROVENANCE.json")).unwrap())
            .unwrap();
    let mut restored = 0;
    for file in provenance["files"].as_array().unwrap() {
        let Some(name) = file["member"]
            .as_str()
            .unwrap()
            .strip_prefix("v6_nonpartitioned/")
        else {
            continue;
        };
        let copy = base.join("testdata").join(file["copy"].as_str().unwrap());
        let bytes = std::fs::read(&copy).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            file["sha256"].as_str().unwrap()
        );
        super::copy_recording_file(&copy, &root.join(name));
        restored += 1;
    }
    assert_eq!(restored, 2, "the sample's two base-file versions");
    root.canonicalize().unwrap()
}

fn failed(hosted: &HostedPlugin, job: &str, code: &str) {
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

fn page<'a>(open: &'a OpenDocumentResultV1, id: &str) -> &'a Page {
    open.document
        .pages
        .iter()
        .find(|page| page.id == id)
        .unwrap()
}
fn fact<'a>(page: &'a Page, label: &str) -> &'a Value {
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
fn active_timeline(open: &OpenDocumentResultV1) -> bool {
    matches!(
        fact(page(open, "overview"), "Completed instants"),
        Value::Link { .. }
    )
}
fn property_rows(open: &OpenDocumentResultV1) -> Vec<&Vec<Value>> {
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
fn matching_properties<'a>(open: &'a OpenDocumentResultV1, key: &str) -> Vec<&'a Vec<Value>> {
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
fn raw_bytes(open: &OpenDocumentResultV1) -> Vec<u8> {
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
fn properties_fixture_scope(open: &OpenDocumentResultV1) {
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

// The effective Worker catalog retains Preview in both feature modes, and
// retains Query only when the Worker's real engineExecution feature is enabled.
fn hudi_row_operation_catalog(hosted: &HostedPlugin) {
    let mut functions = hosted.functions.clone();
    functions.sort();
    let mut expected = vec![
        "hudi.open",
        "hudi.physical",
        "hudi.preview",
        "hudi.recognize",
    ];
    if cfg!(feature = "query") {
        expected.push("hudi.query");
        expected.sort();
    }
    assert_eq!(functions, expected);
    assert_eq!(hosted.live_reads, ["hudi.physical", "hudi.preview"]);
    assert!(hosted.describes_function("hudi.preview"));
    assert_eq!(
        hosted.describes_function("hudi.query"),
        cfg!(feature = "query")
    );
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|compiled| compiled.manifest.id == "hudi")
        .unwrap();
    let adapter = (compiled.create)(Arc::new(
        prisena_plugin_sdk::session_admission::SessionAdmission::default(),
    ));
    assert!(adapter.local_live_read_profile("hudi.preview.v1").is_some());
    // The held footer read uses the same compiled local resource core.
    assert_eq!(
        adapter.local_live_read_profile("hudi.physical.v1"),
        adapter.local_live_read_profile("hudi.preview.v1")
    );
    for operation in ["hudi.open.v1", "hudi.query.v1", "parquet.preview.v1"] {
        assert!(adapter.local_live_read_profile(operation).is_none());
    }
}

// Open publishes a lazy row operation only for a nonempty Frozen recipe; it
// does not read Parquet/schema values or claim a row population in this block.
/// The Query hints a Hudi Open states (ADR-0234, D15): the three metadata
/// tables only beside admitted rows, and column hints only then, the five
/// stored meta columns first. Returns the declared columns after them.
fn hudi_query_hints(open: &OpenDocumentResultV1, admitted: bool) -> Vec<String> {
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
fn hudi_preview_links(open: &OpenDocumentResultV1, nonempty_frozen: bool) {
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
fn metadata_row_operations_refuse(hosted: &HostedPlugin, session: &str) {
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
fn descriptors(device: u64, inode: u64) -> usize {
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
fn released(device: u64, inode: u64, expected: usize) {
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
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(hosted.workbench.session_presentation(session).is_err());
}

/// Read-only inventory of the actual live child, filtered to one disposable
/// canonical source root. This is source FD retirement, not total FDs or P/W.
fn worker_source_descriptors(pid: libc::pid_t, root: &std::path::Path) -> usize {
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        0,
        "the original Worker must remain live"
    );
    let output = std::process::Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid.to_string(), "-F0n"])
        .output()
        .expect("the real child source-FD gate requires read-only Darwin lsof");
    assert!(
        output.status.success(),
        "lsof must return the live process inventory: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let root = root.as_os_str().as_bytes();
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|field| {
            let field = field.strip_prefix(b"\n").unwrap_or(field);
            let Some(path) = field.strip_prefix(b"n") else {
                return false;
            };
            path.starts_with(root)
                && (path.len() == root.len() || path.get(root.len()) == Some(&b'/'))
        })
        .count()
}

fn worker_source_released(pid: libc::pid_t, root: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let count = worker_source_descriptors(pid, root);
        if count == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "live Worker retains {count} FDs beneath {}",
            root.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the exact built hudi-development Worker; exercises real confined active metadata and source-FD retirement"]
fn hudi_spawned_worker_captures_active_metadata_refuses_unsafe_members_and_recovers() {
    use prisena_format_plugin_contract::worker_diagnostics::Kind;

    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::spawn("hudi");
    let binary = super::spawned_worker::worker_binary();
    let children = super::spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let pid = children[0];
    let endpoint = hosted.connection.diagnostic_endpoint().unwrap();
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // This receiver emits Ready only after actual confine_process.
        if endpoint
            .drain()
            .iter()
            .any(|packet| packet.kind == Kind::Ready)
        {
            break;
        }
        assert!(Instant::now() < deadline, "no post-Seatbelt Hudi reply");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.set_generation(0));
    hudi_row_operation_catalog(&hosted);
    let (session, document) = open(&hosted, &source, "spawned-properties");
    properties_fixture_scope(&document);
    assert_eq!(raw_bytes(&document), SOURCE);
    assert!(worker_source_descriptors(pid, &source.root) > 0);
    // Inline property evidence survives source removal before Session release.
    std::fs::remove_file(source.properties()).unwrap();
    assert_eq!(raw_bytes(&document), SOURCE);
    release(&hosted, &session);
    worker_source_released(pid, &source.root);
    for variant in ["missing", "symlink", "fifo", "directory", "malformed"] {
        match variant {
            "missing" => {}
            "symlink" => symlink(outside.properties(), source.properties()).unwrap(),
            "fifo" => {
                let path = CString::new(source.properties().as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "directory" => std::fs::create_dir(source.properties()).unwrap(),
            "malformed" => std::fs::write(source.properties(), b"key=\\u12XZ").unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            &format!("spawned-{variant}"),
            b"{}",
        );
        failed(
            &hosted,
            &job,
            match variant {
                "missing" => "sourceTreeNotFound",
                "malformed" => "hudiInvalidProperties",
                _ => "sourceChanged",
            },
        );
        worker_source_released(pid, &source.root);
        source.restore();
        let (recovered, captured) = open(&hosted, &source, &format!("recover-{variant}"));
        properties_fixture_scope(&captured);
        assert_eq!(raw_bytes(&captured), SOURCE);
        release(&hosted, &recovered);
        worker_source_released(pid, &source.root);
        std::fs::remove_file(source.properties()).unwrap();
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    for (version, layout) in [(6, 1), (8, 2), (9, 2)] {
        let active = Source::new();
        let directory = timeline_profile(&active, version, layout);
        let completed = if layout == 1 {
            "1.commit"
        } else {
            "1_2.commit"
        };
        let pending = "1.commit.requested";
        let unknown = "sidecar\u{1}name";
        let payload = (0..8193).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        std::fs::write(directory.join(completed), &payload).unwrap();
        std::fs::write(directory.join(pending), []).unwrap();
        std::fs::write(directory.join(unknown), b"not selected for payload I/O").unwrap();
        let (session, captured) = open(&hosted, &active, &format!("spawned-active-v{version}"));
        no_timeline_row_authority(&captured);
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured canonical payloads"),
            &Value::count(2)
        );
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured payload bytes"),
            &Value::bytes(payload.len() as u64)
        );
        let names = if layout == 1 {
            vec![completed, pending, "hoodie.properties", unknown]
        } else {
            vec![pending, completed, unknown]
        };
        let rows = timeline_rows(&captured);
        assert_eq!(rows.len(), names.len());
        // Each name reads once, in its row; only a name the row cannot show
        // reads instead as its bytes (D25).
        for (ordinal, expected) in names.iter().enumerate() {
            let hex = captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(block,
                Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
                if title == &format!("Original basename UTF-8 bytes (hex) · listing entry {ordinal}")
                    && text == &prisena_model::document::hex_of(expected.as_bytes())
            ));
            if expected.chars().any(char::is_control) {
                assert!(matches!(rows[ordinal][0], Value::Absent { .. }));
                assert!(hex, "{expected:?}");
            } else {
                assert_eq!(rows[ordinal][0], Value::text(*expected));
                assert!(!hex, "{expected:?}");
            }
        }
        let completed_ordinal = names.iter().position(|name| *name == completed).unwrap();
        let pending_ordinal = names.iter().position(|name| *name == pending).unwrap();
        assert_eq!(rows[completed_ordinal][0], Value::text(completed));
        assert_eq!(rows[completed_ordinal][1], Value::text("1"));
        assert_eq!(rows[completed_ordinal][3], Value::text("commit"));
        assert_eq!(
            rows[completed_ordinal][4],
            Value::text("Completed filename")
        );
        if layout == 1 {
            assert!(matches!(rows[completed_ordinal][2], Value::Absent { .. }));
        } else {
            assert_eq!(rows[completed_ordinal][2], Value::text("2"));
        }
        assert_eq!(rows[pending_ordinal][0], Value::text(pending));
        assert_eq!(rows[pending_ordinal][4], Value::text("Requested filename"));
        assert_eq!(timeline_payload(&captured, completed_ordinal), payload);
        assert!(timeline_payload(&captured, pending_ordinal).is_empty());
        assert!(worker_source_descriptors(pid, &active.root) > 0);
        std::fs::remove_file(directory.join(completed)).unwrap();
        std::fs::remove_file(directory.join(pending)).unwrap();
        assert_eq!(timeline_payload(&captured, completed_ordinal), payload);
        assert!(timeline_payload(&captured, pending_ordinal).is_empty());
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        // A fresh Open sees the new literal namespace on the same live Worker.
        let (session, fresh) = open(
            &hosted,
            &active,
            &format!("spawned-active-v{version}-latest"),
        );
        assert_ne!(
            fresh.overview.source_revision,
            captured.overview.source_revision
        );
        assert_eq!(
            fact(page(&fresh, "timeline-0"), "Captured canonical payloads"),
            &Value::count(0)
        );
        no_timeline_row_authority(&fresh);
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    for variant in [
        "wrong-kind",
        "symlink-directory",
        "symlink-member",
        "special-member",
        "instant-directory",
        "member-limit",
        "aggregate-limit",
        "entry-limit",
        "malformed-name",
    ] {
        let active = Source::new();
        let directory = timeline_profile(&active, 8, 2);
        let outside = Source::new();
        match variant {
            "wrong-kind" => {
                std::fs::remove_dir(&directory).unwrap();
                std::fs::write(&directory, b"file").unwrap();
            }
            "symlink-directory" => {
                std::fs::remove_dir(&directory).unwrap();
                symlink(outside.root.join(".hoodie"), &directory).unwrap();
            }
            "symlink-member" => {
                symlink(outside.properties(), directory.join("1_2.commit")).unwrap()
            }
            "special-member" => {
                let path =
                    CString::new(directory.join("1_2.commit").as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "instant-directory" => std::fs::create_dir(directory.join("1_2.commit")).unwrap(),
            "member-limit" => {
                std::fs::write(directory.join("1_2.commit"), vec![0; 32 * 1024 + 1]).unwrap()
            }
            "aggregate-limit" => {
                for i in 0..5 {
                    std::fs::write(directory.join(format!("{i}_9.commit")), vec![0; 32 * 1024])
                        .unwrap();
                }
            }
            "entry-limit" => {
                for i in 0..129 {
                    std::fs::write(directory.join(format!("unknown-{i}")), []).unwrap();
                }
            }
            "malformed-name" => std::fs::write(directory.join("1.commit.unknown"), []).unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&active.root),
            &format!("spawned-active-{variant}"),
            b"{}",
        );
        failed(
            &hosted,
            &job,
            if matches!(
                variant,
                "symlink-directory" | "symlink-member" | "special-member"
            ) {
                "sourceChanged"
            } else if variant == "entry-limit" {
                "sourceTreeEntryLimit"
            } else {
                "hudiTimelineCaptureRefused"
            },
        );
        worker_source_released(pid, &active.root);
        let metadata = std::fs::symlink_metadata(&directory).unwrap();
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            std::fs::remove_dir_all(&directory).unwrap();
        } else {
            std::fs::remove_file(&directory).unwrap();
        }
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("1_2.commit"), b"recovered").unwrap();
        let (session, recovered) = open(
            &hosted,
            &active,
            &format!("spawned-active-recover-{variant}"),
        );
        assert_eq!(timeline_payload(&recovered, 0), b"recovered");
        no_timeline_row_authority(&recovered);
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    eprintln!(
        "Hudi post-Seatbelt Worker {pid}: nonempty v6/v8/v9 active metadata, exact0/8193-byte windows, original properties and nine active refusals, same-process recovery and source-FD retirement"
    );
    hosted.workbench.shutdown().unwrap();
    drop(endpoint);
    // Invoke ordinary Host supervision teardown. PID absence proves reaping,
    // without distinguishing graceful Shutdown from supervisor fallback.
    drop(hosted);
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        -1,
        "original Worker is reaped after Host shutdown"
    );
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[test]
fn hudi_host_open_preserves_exact_properties_and_settles_then_releases_its_real_session() {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "properties-fixture");
    properties_fixture_scope(&captured);
    assert!(
        matches!(
            page(&captured, "overview").blocks[0],
            Block::KeyValues {
                layout: Some(KeyValuesLayout::Metrics),
                tool: None,
                ..
            }
        ),
        "capture metrics remain in the central page"
    );
    assert_eq!(
        captured.overview.source_path,
        source.root.display().to_string()
    );
    assert_eq!(
        fact(page(&captured, "overview"), "Captured member"),
        &Value::text(MEMBER)
    );
    assert!(matches!(
        fact(page(&captured, "overview"), "Table version"),
        Value::Number { .. } | Value::Absent { .. }
    ));
    assert_eq!(
        fact(
            page(&captured, "properties-0"),
            "Total property occurrences"
        ),
        &Value::count(12)
    );
    assert_eq!(
        fact(page(&captured, "overview"), "Declared table type"),
        &Value::text("COPY_ON_WRITE")
    );
    let duplicate = matching_properties(&captured, "prisena.fixture.duplicate");
    assert_eq!(duplicate.len(), 2);
    for (row, original) in duplicate.iter().zip([
        b"prisena.fixture.duplicate=first".as_slice(),
        b"prisena.fixture.duplicate=last".as_slice(),
    ]) {
        let start = SOURCE
            .windows(original.len())
            .position(|window| window == original)
            .unwrap();
        assert_eq!(row[2], Value::count(start as u64));
        assert_eq!(row[3], Value::count((start + original.len()) as u64));
    }
    assert_eq!(
        (&duplicate[0][1], &duplicate[0][4]),
        (&Value::text("first"), &Value::text("Overwritten"))
    );
    assert_eq!(
        (&duplicate[1][1], &duplicate[1][4]),
        (&Value::text("last"), &Value::text("Last occurrence"))
    );
    assert_eq!(
        matching_properties(&captured, "prisena.fixture.continued")[0][1],
        Value::text("onetwo")
    );
    assert_eq!(
        matching_properties(&captured, "prisena.fixture.unicode")[0][1],
        Value::text("数据")
    );
    assert_eq!(raw_bytes(&captured), SOURCE);
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 1);
    hudi_row_operation_catalog(&hosted);
    hudi_preview_links(&captured, false);
    metadata_row_operations_refuse(&hosted, &session);
    release(&hosted, &session);
    released(inode.dev(), inode.ino(), baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    assert_eq!(
        raw_bytes(&captured),
        SOURCE,
        "claimed inline evidence remains owned by its result value"
    );
}

#[test]
fn hudi_host_inline_windows_reconstruct_non_utf8_source_and_all_bounded_property_occurrences() {
    let source = Source::new();
    let mut bytes = SOURCE.to_vec();
    for ordinal in 0..20 {
        bytes.extend_from_slice(format!("extra{ordinal}=value{ordinal}\n").as_bytes());
    }
    bytes.extend_from_slice(b"latin=\xe9\ncontrol=\\u0000\n#");
    bytes.extend(std::iter::repeat_n(b'x', 9000));
    std::fs::write(source.properties(), &bytes).unwrap();
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "properties-windows");
    properties_fixture_scope(&captured);
    assert_eq!(raw_bytes(&captured), bytes);
    assert_eq!(property_rows(&captured).len(), 34);
    assert_eq!(
        matching_properties(&captured, "latin")[0][1],
        Value::text("é")
    );
    assert!(matches!(
        matching_properties(&captured, "control")[0][1],
        Value::Absent { .. }
    ));
    let mut expected_offset = 0;
    for page in captured
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("properties-"))
    {
        for block in &page.blocks {
            if let Block::Table {
                rows,
                offset,
                total,
                provenance,
                ..
            } = block
            {
                assert_eq!(*offset, Some(expected_offset));
                assert_eq!(*total, Some(34));
                assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
                assert!(rows.len() <= 16);
                expected_offset += rows.len() as u64;
            }
        }
    }
    assert_eq!(expected_offset, 34);
    assert!(captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(
        block, Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
        if title.contains("Decoded value UTF-8 bytes") && text == "00"
    )));
    release(&hosted, &session);
}

#[test]
fn hudi_host_refuses_missing_symlink_fifo_and_directory_properties_then_recovers_on_the_same_host()
{
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::start("hudi");
    for variant in ["missing", "symlink", "fifo", "directory"] {
        std::fs::remove_file(source.properties()).unwrap();
        match variant {
            "missing" => {}
            "symlink" => symlink(outside.properties(), source.properties()).unwrap(),
            "fifo" => {
                let path = CString::new(source.properties().as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "directory" => std::fs::create_dir(source.properties()).unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            variant,
            b"{}",
        );
        failed(
            &hosted,
            &job,
            if variant == "missing" {
                "sourceTreeNotFound"
            } else {
                "sourceChanged"
            },
        );
        source.restore();
        let (session, captured) = open(&hosted, &source, &format!("recover-{variant}"));
        assert_eq!(raw_bytes(&captured), SOURCE);
        let inode = std::fs::metadata(source.properties()).unwrap();
        release(&hosted, &session);
        released(inode.dev(), inode.ino(), 0);
    }
    let metadata_dir = source.root.join(".hoodie");
    let saved = source.root.join("saved-hoodie");
    std::fs::rename(&metadata_dir, &saved).unwrap();
    symlink(outside.root.join(".hoodie"), &metadata_dir).unwrap();
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "symlink-parent",
        b"{}",
    );
    failed(&hosted, &job, "sourceChanged");
    std::fs::remove_file(&metadata_dir).unwrap();
    std::fs::rename(saved, metadata_dir).unwrap();
    let (session, captured) = open(&hosted, &source, "recover-parent-symlink");
    assert_eq!(raw_bytes(&captured), SOURCE);
    release(&hosted, &session);
}

#[test]
fn hudi_host_keeps_path_bearing_values_declarative_and_refuses_unadmitted_source_forms_and_payloads()
 {
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::start("hudi");
    let invalid = hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            "outside-selected-member",
            LocalSourceSelection::TableRootWithMetadata {
                root: &source.root,
                metadata: &outside.properties(),
            },
        )
        .unwrap_err();
    assert_eq!(invalid.code, SelectedHostErrorCode::InvalidAuthority);
    let properties = source.properties();
    hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            "standalone-file",
            LocalSourceSelection::StandaloneFile(&properties),
        )
        .unwrap();
    let denied = hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "standalone-file".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap_err();
    assert_eq!(denied.code, SelectedHostErrorCode::PermissionDenied);
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRootWithMetadata {
            root: &source.root,
            metadata: &properties,
        },
        "selected-member",
        b"{}",
    );
    failed(&hosted, &job, "unsupportedSource");
    for (id, payload) in [
        ("path-payload", br#"{"path":"../../outside"}"#.as_slice()),
        ("query-payload", br#"{"query":true}"#.as_slice()),
        ("null-payload", b"null".as_slice()),
        ("array-payload", b"[]".as_slice()),
    ] {
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            id,
            payload,
        );
        failed(&hosted, &job, "privateSchemaMismatch");
    }
    let mut bytes = SOURCE.to_vec();
    bytes.extend_from_slice(
        b"hoodie.base.path=file:///outside\nhoodie.table.version=8\nhoodie.timeline.layout.version=2\nhoodie.timeline.path=../../outside\n",
    );
    std::fs::write(source.properties(), &bytes).unwrap();
    // The unsupported layout-two path keeps this properties-only. The fixed
    // timeline FIFO must not be listed, opened or followed as a fallback.
    let timeline =
        CString::new(source.root.join(".hoodie/timeline").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(timeline.as_ptr(), 0o600) }, 0);
    let (session, captured) = open(&hosted, &source, "declarations-only");
    assert_eq!(raw_bytes(&captured), bytes);
    assert_eq!(
        matching_properties(&captured, "hoodie.timeline.path")[0][1],
        Value::text("../../outside")
    );
    properties_fixture_scope(&captured);
    release(&hosted, &session);
}

#[test]
fn hudi_host_preserves_properties_failure_classes_and_source_budget_refusal_with_recovery() {
    let source = Source::new();
    let hosted = HostedPlugin::start("hudi");
    let population = (0..257)
        .map(|ordinal| format!("k{ordinal}=v\n"))
        .collect::<String>()
        .into_bytes();
    for (id, bytes, code) in [
        (
            "malformed-unicode",
            b"key=\\u12xz\n".to_vec(),
            "hudiInvalidProperties",
        ),
        (
            "unpaired-surrogate",
            b"key=\\uD800\n".to_vec(),
            "hudiUnsupportedProperties",
        ),
        (
            "source-limit",
            vec![b'#'; 64 * 1024 + 1],
            "tableInputMetadataLimit",
        ),
        ("occurrence-limit", population, "hudiBudgetExceeded"),
    ] {
        std::fs::write(source.properties(), bytes).unwrap();
        let inode = std::fs::metadata(source.properties()).unwrap();
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            id,
            b"{}",
        );
        failed(&hosted, &job, code);
        released(inode.dev(), inode.ino(), 0);
        source.restore();
        let (session, captured) = open(&hosted, &source, &format!("recover-{id}"));
        assert_eq!(raw_bytes(&captured), SOURCE);
        release(&hosted, &session);
        let inode = std::fs::metadata(source.properties()).unwrap();
        released(inode.dev(), inode.ino(), 0);
    }
}

#[test]
fn hudi_host_discard_releases_the_unclaimed_native_session_and_exact_source_descriptor() {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "discard-properties",
        b"{}",
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    hosted
        .workbench
        .discard_result(&job, terminal.result.unwrap())
        .unwrap();
    released(inode.dev(), inode.ino(), baseline);
    let ownership = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            ownership.sessions,
            ownership.jobs,
            ownership.fetched_result_count,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0, 0)
    );
    let (session, captured) = open(&hosted, &source, "recover-after-discard");
    assert_eq!(raw_bytes(&captured), SOURCE);
    release(&hosted, &session);
}

#[test]
fn hudi_host_window_shutdown_releases_fetched_unclaimed_result_and_native_source_while_inline_values_survive()
 {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let root_inode = std::fs::metadata(&source.root).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let root_baseline = descriptors(root_inode.dev(), root_inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "shutdown-properties",
        b"{}",
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let captured: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    captured.validate().unwrap();
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_count,
        1
    );
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    hosted.workbench.shutdown().unwrap();
    let ownership = hosted.workbench.ownership_snapshot();
    assert!(ownership.closed);
    assert_eq!(
        (
            ownership.jobs,
            ownership.sessions,
            ownership.prepared_submissions,
            ownership.fetched_result_count,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0, 0, 0)
    );
    released(inode.dev(), inode.ino(), baseline);
    released(root_inode.dev(), root_inode.ino(), root_baseline);
    assert_eq!(raw_bytes(&captured), SOURCE);
}

fn timeline_profile(source: &Source, version: u8, layout: u8) -> PathBuf {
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

fn timeline_rows(open: &OpenDocumentResultV1) -> Vec<&Vec<Value>> {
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

fn timeline_payload(open: &OpenDocumentResultV1, ordinal: usize) -> Vec<u8> {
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

fn no_timeline_row_authority(open: &OpenDocumentResultV1) {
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

#[test]
fn hudi_host_active_v6_v8_v9_keep_nonempty_names_and_exact_inline_payloads_without_rows() {
    let hosted = HostedPlugin::start("hudi");
    for (version, layout) in [(6, 1), (8, 2), (9, 2)] {
        let source = Source::new();
        let directory = timeline_profile(&source, version, layout);
        let completed = if layout == 1 {
            "1.commit"
        } else {
            "1_2.commit"
        };
        let pending = "1.commit.requested";
        let payload = (0..8193).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        std::fs::write(directory.join(completed), &payload).unwrap();
        std::fs::write(directory.join(pending), []).unwrap();
        std::fs::write(directory.join("2.vendor"), vec![b'x'; 40 * 1024]).unwrap();
        let control = "sidecar\u{1}name";
        std::fs::write(directory.join(control), b"not an instant payload").unwrap();
        let inode = std::fs::metadata(directory.join(completed)).unwrap();
        let (session, captured) = open(&hosted, &source, &format!("active-v{version}"));
        no_timeline_row_authority(&captured);
        assert!(active_timeline(&captured));
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured canonical payloads"),
            &Value::count(2)
        );
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured payload bytes"),
            &Value::bytes(payload.len() as u64)
        );
        let rows = timeline_rows(&captured);
        let ordinal = rows
            .iter()
            .position(|row| row[0] == Value::text(completed))
            .unwrap();
        let empty = rows
            .iter()
            .position(|row| row[0] == Value::text(pending))
            .unwrap();
        assert_eq!(rows[ordinal][1], Value::text("1"));
        if layout == 1 {
            assert!(matches!(rows[ordinal][2], Value::Absent { .. }));
        } else {
            assert_eq!(rows[ordinal][2], Value::text("2"));
        }
        assert_eq!(rows[ordinal][3], Value::text("commit"));
        assert_eq!(rows[ordinal][4], Value::text("Completed filename"));
        assert_eq!(timeline_payload(&captured, ordinal), payload);
        assert!(timeline_payload(&captured, empty).is_empty());
        assert_eq!(rows[empty][1], Value::text("1"));
        assert_eq!(rows[empty][4], Value::text("Requested filename"));
        let unknown = rows
            .iter()
            .find(|row| row[0] == Value::text("2.vendor"))
            .unwrap();
        assert!(matches!(unknown[7], Value::Absent { .. }));
        assert!(captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(block,
            Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
            if title.contains("basename UTF-8 bytes") && text == &prisena_model::document::hex_of(control.as_bytes())
        )));
        assert!(descriptors(inode.dev(), inode.ino()) > 0);
        hudi_preview_links(&captured, false);
        metadata_row_operations_refuse(&hosted, &session);
        // Existing inline values do not reread a replaced source. A fresh Open
        // captures the new literal payload and must issue a different Revision.
        std::fs::write(directory.join(completed), b"changed").unwrap();
        assert_eq!(timeline_payload(&captured, ordinal), payload);
        release(&hosted, &session);
        released(inode.dev(), inode.ino(), 0);
        let (next, fresh) = open(&hosted, &source, &format!("active-v{version}-latest"));
        assert_ne!(
            captured.overview.source_revision,
            fresh.overview.source_revision
        );
        let ordinal = timeline_rows(&fresh)
            .iter()
            .position(|row| row[0] == Value::text(completed))
            .unwrap();
        assert_eq!(timeline_payload(&fresh, ordinal), b"changed");
        release(&hosted, &next);
    }
}

#[test]
fn hudi_host_layout_two_absence_is_evidence_and_wrong_kind_unsafe_limits_refuse_with_recovery() {
    let hosted = HostedPlugin::start("hudi");
    let absent = Source::new();
    timeline_profile(&absent, 8, 2);
    std::fs::remove_dir(absent.root.join(".hoodie/timeline")).unwrap();
    let (session, captured) = open(&hosted, &absent, "absent-active");
    assert_eq!(
        fact(page(&captured, "timeline-0"), "Namespace observation"),
        &Value::text("absent from captured metadata directory")
    );
    assert!(timeline_rows(&captured).is_empty());
    no_timeline_row_authority(&captured);
    release(&hosted, &session);
    for variant in [
        "wrong-kind",
        "symlink-directory",
        "symlink-member",
        "special-member",
        "instant-directory",
        "member-limit",
        "aggregate-limit",
        "entry-limit",
        "malformed-name",
    ] {
        let source = Source::new();
        let directory = timeline_profile(&source, 8, 2);
        let outside = Source::new();
        match variant {
            "wrong-kind" => {
                std::fs::remove_dir(&directory).unwrap();
                std::fs::write(&directory, b"file").unwrap();
            }
            "symlink-directory" => {
                std::fs::remove_dir(&directory).unwrap();
                symlink(outside.root.join(".hoodie"), &directory).unwrap();
            }
            "symlink-member" => {
                symlink(outside.properties(), directory.join("1_2.commit")).unwrap()
            }
            "special-member" => {
                let path =
                    CString::new(directory.join("1_2.commit").as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "instant-directory" => std::fs::create_dir(directory.join("1_2.commit")).unwrap(),
            "member-limit" => {
                std::fs::write(directory.join("1_2.commit"), vec![0; 32 * 1024 + 1]).unwrap()
            }
            "aggregate-limit" => {
                for i in 0..5 {
                    std::fs::write(directory.join(format!("{i}_9.commit")), vec![0; 32 * 1024])
                        .unwrap();
                }
            }
            "entry-limit" => {
                for i in 0..129 {
                    std::fs::write(directory.join(format!("unknown-{i}")), []).unwrap();
                }
            }
            "malformed-name" => std::fs::write(directory.join("1.commit.unknown"), []).unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            &format!("active-{variant}"),
            b"{}",
        );
        failed(
            &hosted,
            &job,
            if matches!(
                variant,
                "symlink-directory" | "symlink-member" | "special-member"
            ) {
                "sourceChanged"
            } else if variant == "entry-limit" {
                "sourceTreeEntryLimit"
            } else {
                "hudiTimelineCaptureRefused"
            },
        );
        let metadata = std::fs::symlink_metadata(&directory).unwrap();
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            std::fs::remove_dir_all(&directory).unwrap();
        } else {
            std::fs::remove_file(&directory).unwrap();
        }
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("1_2.commit"), b"recovered").unwrap();
        let (session, captured) = open(&hosted, &source, &format!("active-recover-{variant}"));
        assert_eq!(timeline_payload(&captured, 0), b"recovered");
        release(&hosted, &session);
    }
}

/// Deterministically cancel the actual Host Job before delegating to the real
/// generated adapter. This proves cancellation/recovery, not mid-capture drain.
struct BeforeActiveCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    entered: std::sync::mpsc::SyncSender<()>,
    first: AtomicBool,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for BeforeActiveCapture {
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
        if self.first.swap(false, Ordering::AcqRel) {
            self.entered.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                context.is_cancelled(),
                "actual Host cancellation must reach the original context"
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
fn hudi_host_active_open_cancellation_before_capture_preserves_context_and_recovers() {
    let source = Source::new();
    let directory = timeline_profile(&source, 9, 2);
    std::fs::write(directory.join("1_2.commit"), b"actual metadata").unwrap();
    let inode = std::fs::metadata(directory.join("1_2.commit")).unwrap();
    let (entered, receiver) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("hudi", move |inner| {
        Arc::new(BeforeActiveCapture {
            inner,
            entered,
            first: AtomicBool::new(true),
        })
    });
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "cancel-active",
        b"{}",
    );
    receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    let worker = hosted.workbench.job_worker(&job).unwrap();
    assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    released(inode.dev(), inode.ino(), 0);
    let (session, captured) = open(&hosted, &source, "after-active-cancel");
    assert_eq!(timeline_payload(&captured, 0), b"actual metadata");
    no_timeline_row_authority(&captured);
    release(&hosted, &session);
    released(inode.dev(), inode.ino(), 0);
}

#[test]
fn hudi_host_active_listing_pages_and_empty_payloads_stay_inline_and_cross_reference_exactly() {
    let source = Source::new();
    let directory = timeline_profile(&source, 9, 2);
    let names = (0..17)
        .map(|i| format!("{i:04}_9999.commit"))
        .collect::<Vec<_>>();
    for name in &names {
        std::fs::write(directory.join(name), []).unwrap();
    }
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "active-listing-windows");
    no_timeline_row_authority(&captured);
    assert_eq!(timeline_rows(&captured).len(), names.len());
    for (ordinal, name) in names.iter().enumerate() {
        assert_eq!(timeline_rows(&captured)[ordinal][0], Value::text(name));
        assert!(timeline_payload(&captured, ordinal).is_empty());
    }
    for (id, offset, count) in [("timeline-0", 0, 16), ("timeline-16", 16, 1)] {
        let block = page(&captured, id)
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table {
                    rows,
                    offset,
                    total,
                    more,
                    previous,
                    ..
                } => Some((rows, offset, total, more, previous)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            (block.0.len(), *block.1, *block.2),
            (count, Some(offset), Some(17))
        );
        assert!(block.3.is_none() && block.4.is_none());
    }
    // The Outline nests each window family under its section row: every
    // page is reached through it, and every row opens a listed page.
    fn walk<'a>(
        nodes: &'a [prisena_model::document::OutlineNode],
        into: &mut Vec<&'a prisena_model::document::OutlineNode>,
    ) {
        for node in nodes {
            into.push(node);
            walk(&node.children, into);
        }
    }
    let mut nodes = Vec::new();
    walk(&captured.document.outline, &mut nodes);
    assert!(captured.document.pages.len() <= prisena_model::document::MAX_DOCUMENT_PAGES);
    for page in &captured.document.pages {
        assert!(
            nodes
                .iter()
                .any(|node| node.page_id.as_ref() == Some(&page.id)),
            "{} is reached through the Outline",
            page.id
        );
    }
    for node in &nodes {
        if let Some(id) = &node.page_id {
            assert!(captured.document.pages.iter().any(|page| &page.id == id));
        }
    }
    let timeline = captured
        .document
        .outline
        .iter()
        .find(|node| node.id == "timeline")
        .unwrap();
    assert_eq!(timeline.page_id.as_deref(), Some("timeline-0"));
    assert_eq!(
        timeline
            .children
            .iter()
            .take(2)
            .map(|node| node.label.as_str())
            .collect::<Vec<_>>(),
        ["Entries 0–16", "Entries 16–17"]
    );
    release(&hosted, &session);
}

#[path = "hudi_cow_host_tests.rs"]
mod cow_recipe;

// Ordinary generated-factory/Host regressions; compiled with this real harness.
#[path = "../../../../plugins/formats/hudi/native/checks/mor_raw_compatibility/ordinary_open_hosted_tests.rs"]
mod mor_raw_compatibility;
