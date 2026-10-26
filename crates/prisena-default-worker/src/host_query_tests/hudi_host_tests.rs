//! Actual generated Hudi factory, runtime, Host and core Open over disposable
//! local properties inputs. The explicitly ignored spawned gate additionally
//! uses actual process supervision and Seatbelt. Native GUI remains separate.
use super::*;
use prisena_core::{SelectedHostErrorCode, SessionReferenceKind};
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, KeyValuesLayout, OpenDocumentResultV1, Page, Value,
};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, symlink};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MEMBER: &str = ".hoodie/hoodie.properties";
const SOURCE: &[u8] =
    include_bytes!("../../../../test-data/hudi-properties-only/.hoodie/hoodie.properties");
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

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

/// The existing ignored recorder calls the generated factory through the same
/// real Host/runtime delivery, decoder and acknowledgement as these tests.
/// The tracked fixture is read only and never owned by the disposable Source.
pub(super) fn recording_payload(hosted: &HostedPlugin) -> (String, Vec<u8>) {
    let root = fixture("hudi-properties-only");
    let job = submit(
        hosted,
        LocalSourceSelection::TableRoot(&root),
        "record-hudi-properties",
        b"{}",
    );
    let (session, bytes, document) = claim(hosted, &job);
    assert_eq!(document.overview.source_name, "hudi-properties-only");
    properties_only(&document);
    assert_eq!(raw_bytes(&document), SOURCE);
    (session, bytes)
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
        let code = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Code {
                    text,
                    provenance: Some(BlockProvenance::SourceArtifact),
                    ..
                } => Some(text),
                _ => None,
            })
            .unwrap();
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
        assert_eq!(view.first_window.as_deref(), Some(code.as_str()));
        let window = decode_hex(code);
        assert_eq!(window.len() as u64, view.length);
        bytes.extend(window);
    }
    bytes
}
fn properties_only(open: &OpenDocumentResultV1) {
    assert!(open.overview.file_size.is_none());
    assert!(open.overview.modified_at.is_none());
    assert!(open.overview.query_columns.is_empty());
    assert!(open.overview.query_tables.is_empty());
    let overview = serde_json::to_value(&open.overview).unwrap();
    assert!(overview.get("fileSize").is_none());
    assert!(overview.get("modifiedAt").is_none());
    assert!(
        open.overview
            .source_revision
            .starts_with("hudi-properties-sha256:")
    );
    assert!(matches!(
        fact(page(open, "overview"), "Snapshot"),
        Value::Absent { .. }
    ));
    assert!(matches!(
        fact(page(open, "overview"), "Checksum"),
        Value::Absent { .. }
    ));
    assert!(open.overview.warnings.iter().any(|warning| {
        warning.contains("Properties only")
            && warning.contains(
                "Timeline, schemas, file groups, file slices, data and log files are not read",
            )
            && warning.contains("Preview and Query are not admitted")
    }));
    for page in &open.document.pages {
        assert!(
            page.blocks.iter().any(|block| matches!(
                block,
                Block::KeyValues { rows, tool: Some(BlockTool::Properties), .. } if !rows.is_empty()
            )),
            "every inline page supplies actual facts to its routed Properties Tool"
        );
        assert!(page.load.is_none());
        assert!(page.detail.is_none());
        assert!(page.actions.is_empty());
        for block in &page.blocks {
            match block {
                Block::Rows { .. } | Block::Custom { .. } => {
                    panic!("properties-only Open acquired row/private UI authority")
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

#[test]
#[ignore = "needs a built hudi-development Worker; exercises actual confined process supervision"]
fn hudi_spawned_worker_preserves_inline_properties_refuses_unsafe_members_and_recovers() {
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
        // This receiver emits Ready only after the actual confine_process call.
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
    assert!(hosted.live_reads.is_empty());
    assert!(!hosted.describes_function("hudi.query"));
    assert!(!hosted.describes_function("hudi.preview"));
    let (session, document) = open(&hosted, &source, "spawned-properties");
    properties_only(&document);
    assert_eq!(raw_bytes(&document), SOURCE);

    // Every window is inline: old evidence is still exact after source removal.
    std::fs::remove_file(source.properties()).unwrap();
    assert_eq!(raw_bytes(&document), SOURCE);
    release(&hosted, &session);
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
        source.restore();
        let (recovered, captured) = open(&hosted, &source, &format!("recover-{variant}"));
        properties_only(&captured);
        assert_eq!(raw_bytes(&captured), SOURCE);
        release(&hosted, &recovered);
        std::fs::remove_file(source.properties()).unwrap();
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    eprintln!(
        "Hudi post-Seatbelt Worker {pid}: exact inline Open, five refusals and same-process recovery"
    );
    drop(endpoint);
    drop(hosted);
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        -1,
        "Worker is reaped on shutdown"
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
    properties_only(&captured);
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
    assert_eq!(
        fact(page(&captured, "overview"), "Captured source bytes"),
        &Value::bytes(SOURCE.len() as u64)
    );
    assert_eq!(
        fact(page(&captured, "overview"), "Property occurrences"),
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
    assert!(hosted.live_reads.is_empty());
    let mut functions = hosted.functions.clone();
    functions.sort();
    assert_eq!(functions, ["hudi.open", "hudi.recognize"]);
    for function in ["hudi.query", "hudi.preview"] {
        assert!(!hosted.describes_function(function));
    }
    let refused = hosted
        .workbench
        .submit_session_query(
            "hudi.query",
            &session,
            PrivateFormatPayload::new(br#"{"sql":"SELECT * FROM data"}"#.to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap_err();
    assert_eq!(refused.code, SelectedHostErrorCode::UnknownOperation);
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
    properties_only(&captured);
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
        b"hoodie.base.path=file:///outside\nhoodie.timeline.path=../../outside\n",
    );
    std::fs::write(source.properties(), &bytes).unwrap();
    // A FIFO under the metadata directory remains unrelated to this exact
    // member capture; no listing or timeline authority is acquired.
    let timeline =
        CString::new(source.root.join(".hoodie/timeline").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(timeline.as_ptr(), 0o600) }, 0);
    let (session, captured) = open(&hosted, &source, "declarations-only");
    assert_eq!(raw_bytes(&captured), bytes);
    assert_eq!(
        matching_properties(&captured, "hoodie.timeline.path")[0][1],
        Value::text("../../outside")
    );
    properties_only(&captured);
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
