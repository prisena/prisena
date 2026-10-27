//! Real Host-delivered root-plus-metadata grants and the compiled JSON adapter.
//! Ordinary source tests run in-process; ignored smoke cases drive the built
//! Worker through actual confined supervision. Neither provides native GUI QA.
use super::*;
use prisena_core::SessionReferenceKind;
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Value};
use serde_json::json;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Source {
    root: PathBuf,
}
impl Source {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-iceberg-host-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("metadata")).unwrap();
        std::fs::write(root.join("metadata/selected.json"), fixture_bytes()).unwrap();
        std::fs::write(
            root.join("metadata/99999.metadata.json"),
            b"unselected malformed latest-looking source",
        )
        .unwrap();
        Self {
            root: root.canonicalize().unwrap(),
        }
    }
    fn selected(&self) -> PathBuf {
        self.root.join("metadata/selected.json")
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn fixture_bytes() -> &'static [u8] {
    include_bytes!("../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json")
}

pub(super) const FIXTURE_NAME: &str = "iceberg-json-v2";

/// Copy only the two tracked JSON members into the recorder's neutral root.
/// The selected member remains explicit; the latest-looking companion is never
/// discovered or selected by the adapter. Source witnesses remain real.
pub(super) fn recording() -> (PathBuf, PathBuf) {
    let root = PathBuf::from("/tmp/prisena-browser-mock").join(FIXTURE_NAME);
    std::fs::create_dir_all(root.join("metadata")).unwrap();
    let selected = "metadata/00001.metadata.json";
    for member in [selected, "metadata/99999.metadata.json"] {
        let copy = root.join(member);
        std::fs::copy(fixture(FIXTURE_NAME).join(member), &copy).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&copy)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_millis(RECORDED_MODIFIED_MILLIS))
            .unwrap();
    }
    let root = root.canonicalize().unwrap();
    let metadata = root.join(selected);
    (root, metadata)
}

fn open(
    hosted: &HostedPlugin,
    root: &Path,
    metadata: Option<&Path>,
    request: &str,
) -> Result<(String, OpenDocumentResultV1), Box<JobSnapshot>> {
    let (session, payload) = open_payload(hosted, root, metadata, request)?;
    let document = serde_json::from_slice(&payload).unwrap();
    Ok((session, document))
}

/// The exact real Worker Open bytes, validated before the existing Host claim.
/// Tests and recording share one actual TableRootWithMetadata delivery path.
pub(super) fn open_payload(
    hosted: &HostedPlugin,
    root: &Path,
    metadata: Option<&Path>,
    request: &str,
) -> Result<(String, Vec<u8>), Box<JobSnapshot>> {
    let selection = match metadata {
        Some(metadata) => LocalSourceSelection::TableRootWithMetadata { root, metadata },
        None => LocalSourceSelection::TableRoot(root),
    };
    hosted
        .workbench
        .accept_local_source("iceberg.open.v1", request, selection)
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "iceberg.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    if state(&terminal) != JobState::Succeeded {
        return Err(Box::new(terminal));
    }
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    Ok((session, result.private_result))
}
fn raw(hosted: &HostedPlugin, session: &str) -> Vec<u8> {
    let page: DocumentPageResultV1 =
        serde_json::from_value(hosted.project("iceberg.raw.v1", session, b"{}")).unwrap();
    page.validate().unwrap();
    page.page
        .blocks
        .into_iter()
        .find_map(|block| match block {
            Block::Code { text, .. } => Some(text.into_bytes()),
            _ => None,
        })
        .unwrap()
}

/// Count only the exact fixture inode, avoiding process-wide FD counts and
/// unrelated parallel tests. fstat observes existing descriptors, not a new
/// authority to open the metadata display path.
fn held_metadata_descriptors(device: u64, inode: u64) -> usize {
    std::fs::read_dir("/dev/fd")
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            let Some(fd) = entry
                .file_name()
                .to_str()
                .and_then(|value| value.parse::<i32>().ok())
            else {
                return false;
            };
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } != 0 {
                return false;
            }
            let stat = unsafe { stat.assume_init() };
            stat.st_dev as u128 == device as u128 && stat.st_ino as u128 == inode as u128
        })
        .count()
}

#[test]
fn mutation_after_real_covered_prepare_refuses_original_source_and_drops_unpublished_bill() {
    use std::io::Write;
    let source = Source::new();
    let metadata = std::fs::metadata(source.selected()).unwrap();
    let (device, inode) = (metadata.dev(), metadata.ino());
    let baseline = held_metadata_descriptors(device, inode);
    assert_eq!(baseline, 0);
    let admission = Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default());
    let probe = Arc::new(prisena_plugin_iceberg::IcebergOpenProbe::default());
    let path = source.selected();
    let observed_admission = admission.clone();
    let (sent, observed) = std::sync::mpsc::sync_channel(1);
    probe.before_next_final_verification(move |policy| {
        let full = policy.process_retained_mib * 1024 * 1024;
        assert!(
            observed_admission.retained_headroom(policy).unwrap() < full,
            "the real prepared unpublished Session already holds its original bill"
        );
        assert!(
            held_metadata_descriptors(device, inode) > baseline,
            "the exact selected metadata descriptor is held"
        );
        // Append changes length regardless of filesystem timestamp resolution.
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(b"\n")
            .unwrap();
        sent.send(policy).unwrap();
        Ok(())
    });
    let actual_admission = admission.clone();
    let actual_probe = probe.clone();
    let hosted = HostedPlugin::start_with_adapter("iceberg", move |_default| {
        prisena_plugin_iceberg::create_open_probe(actual_admission, actual_probe)
    });
    let failed = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "mutate-before-final-verify",
    )
    .unwrap_err();
    let policy = observed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
    assert!(
        probe.take_covered_lease().is_none(),
        "a failed Open published no covered Session"
    );
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        policy.process_retained_mib * 1024 * 1024
    );
    assert_eq!(
        held_metadata_descriptors(device, inode),
        baseline,
        "unpublished metadata descriptor drained"
    );
    std::fs::write(source.selected(), fixture_bytes()).unwrap();
    let (session, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "recover-after-final-verify",
    )
    .unwrap();
    let lease = probe.take_covered_lease().unwrap();
    assert_eq!(lease.captured_metadata().unwrap(), fixture_bytes());
    let (released, native_release) = std::sync::mpsc::sync_channel(1);
    probe.after_next_native_session_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    native_release.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        lease.strong_count(),
        1,
        "native lookup removal leaves only the actual covered lease"
    );
    drop(lease);
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        policy.process_retained_mib * 1024 * 1024
    );
    assert_eq!(held_metadata_descriptors(device, inode), baseline);
}

#[test]
fn last_actual_covered_lease_keeps_metadata_descriptor_and_original_admission_after_lookup_release()
{
    let source = Source::new();
    let metadata = std::fs::metadata(source.selected()).unwrap();
    let (device, inode) = (metadata.dev(), metadata.ino());
    let baseline = held_metadata_descriptors(device, inode);
    assert_eq!(baseline, 0);
    let admission = Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default());
    let probe = Arc::new(prisena_plugin_iceberg::IcebergOpenProbe::default());
    let (sent, observed) = std::sync::mpsc::sync_channel(1);
    probe.before_next_final_verification(move |policy| {
        sent.send(policy).unwrap();
        Ok(())
    });
    let actual_admission = admission.clone();
    let actual_probe = probe.clone();
    let hosted = HostedPlugin::start_with_adapter("iceberg", move |_default| {
        prisena_plugin_iceberg::create_open_probe(actual_admission, actual_probe)
    });
    let (session, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "hold-actual-covered",
    )
    .unwrap();
    let policy = observed.recv_timeout(Duration::from_secs(5)).unwrap();
    let full = policy.process_retained_mib * 1024 * 1024;
    let billed = admission.retained_headroom(policy).unwrap();
    assert!(billed < full);
    let lease = probe.take_covered_lease().unwrap();
    assert_eq!(held_metadata_descriptors(device, inode), baseline + 1);
    assert_eq!(
        lease.strong_count(),
        2,
        "the native store and explicit lease own the same covered Arc"
    );
    let (released, native_release) = std::sync::mpsc::sync_channel(1);
    probe.after_next_native_session_release(move || released.send(()).unwrap());
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(
        hosted
            .workbench
            .project_retained(
                "iceberg.raw.v1",
                &session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
            )
            .is_err()
    );
    // Host lookup removal and the Runtime's release ACK schedule native
    // cleanup. Neither is an actual SessionStore/last-owner cleanup barrier.
    native_release.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        lease.strong_count(),
        1,
        "the real native store has dropped its original owner"
    );
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        billed,
        "lookup removal cannot refund the original actual owner"
    );
    assert_eq!(held_metadata_descriptors(device, inode), baseline + 1);
    assert_eq!(lease.captured_metadata().unwrap(), fixture_bytes());
    drop(lease);
    assert_eq!(
        held_metadata_descriptors(device, inode),
        baseline,
        "last owner drops its metadata FD"
    );
    assert_eq!(
        admission.retained_headroom(policy).unwrap(),
        full,
        "last owner returns the original bill"
    );
}

#[test]
fn exact_explicit_selected_bytes_survive_source_mutation_and_lookup_release() {
    let source = Source::new();
    let hosted = HostedPlugin::start("iceberg");
    assert_eq!(
        hosted.describes_function("iceberg.query"),
        cfg!(feature = "query")
    );
    assert!(hosted.describes_function("iceberg.preview"));
    let (session, document) =
        open(&hosted, &source.root, Some(&source.selected()), "selected").unwrap();
    assert!(document.overview.file_size.is_none());
    assert!(document.overview.query_tables.is_empty());
    assert!(
        document
            .overview
            .source_revision
            .starts_with("iceberg-json-sha256:")
    );
    assert_eq!(raw(&hosted, &session), fixture_bytes());
    std::fs::write(
        source.selected(),
        b"source mutated after its completed capture",
    )
    .unwrap();
    std::fs::remove_file(source.selected()).unwrap();
    let retained = raw(&hosted, &session);
    assert_eq!(retained, fixture_bytes());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    assert!(
        hosted
            .workbench
            .project_retained(
                "iceberg.raw.v1",
                &session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
            )
            .is_err()
    );
    assert_eq!(retained, fixture_bytes());
}

#[test]
fn root_only_or_invalid_selected_json_publishes_no_fallback_session() {
    let source = Source::new();
    let hosted = HostedPlugin::start("iceberg");
    let failed = open(&hosted, &source.root, None, "root-only").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("unsupportedSource"));
    let failed = open(
        &hosted,
        &source.root,
        Some(&source.root.join("metadata/99999.metadata.json")),
        "invalid-exact",
    )
    .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("icebergInvalidMetadata")
    );
    // The valid selected member remains independent of every failed recipe.
    assert!(open(&hosted, &source.root, Some(&source.selected()), "recover").is_ok());
}

#[test]
fn source_ceiling_is_checked_before_parsing_and_no_external_declarations_are_followed() {
    let source = Source::new();
    let hosted = HostedPlugin::start("iceberg");
    std::fs::write(source.selected(), vec![b' '; 64 * 1024 + 1]).unwrap();
    let failed = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "source-limit",
    )
    .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("tableInputMetadataLimit")
    );
    let mut metadata: serde_json::Value = serde_json::from_slice(fixture_bytes()).unwrap();
    metadata["location"] = json!("file:///this-path-must-not-be-opened");
    metadata["snapshots"][0]["manifest-list"] =
        json!("https://this-host-must-not-be-contacted/list.avro");
    let bytes = serde_json::to_vec(&metadata).unwrap();
    std::fs::write(source.selected(), &bytes).unwrap();
    let (session, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "display-only",
    )
    .unwrap();
    assert_eq!(raw(&hosted, &session), bytes);
}

fn release_spawned_session(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(
        hosted
            .workbench
            .project_retained(
                "iceberg.raw.v1",
                session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
            )
            .is_err(),
        "released Host lookup cannot call a retained projection"
    );
}

#[test]
#[ignore = "needs a built iceberg-development Worker; exercises actual confined process supervision"]
fn iceberg_spawned_worker_binds_only_explicit_metadata_and_recovers_after_refusal() {
    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    let hosted = HostedPlugin::spawn("iceberg");
    assert_eq!(hosted.live_reads, ["iceberg.physical", "iceberg.preview"]);
    assert!(hosted.describes_function("iceberg.preview"));
    assert!(hosted.describes_function("iceberg.query"));

    let root_only = open(&hosted, &source.root, None, "spawned-root-only").unwrap_err();
    assert_eq!(state(&root_only), JobState::Failed);
    assert_eq!(
        failure_code(&root_only).as_deref(),
        Some("unsupportedSource")
    );
    assert!(root_only.result.is_none());
    let malformed = open(
        &hosted,
        &source.root,
        Some(&source.root.join("metadata/99999.metadata.json")),
        "spawned-exact-malformed",
    )
    .unwrap_err();
    assert_eq!(state(&malformed), JobState::Failed);
    assert_eq!(
        failure_code(&malformed).as_deref(),
        Some("icebergInvalidMetadata")
    );
    assert!(malformed.result.is_none());

    // The latest-looking companion is malformed. Selecting this older member
    // still succeeds, and selecting the companion above cannot fall back here.
    let (session, document) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-explicit-selected",
    )
    .unwrap();
    assert!(document.overview.query_tables.is_empty());
    assert!(
        document.document.pages[0]
            .blocks
            .iter()
            .any(|block| match block {
                Block::KeyValues { rows, .. } => rows.iter().any(|row| {
                    row.label == "Selected metadata member"
                        && row.value == Value::text("metadata/selected.json")
                }),
                _ => false,
            })
    );
    assert_eq!(raw(&hosted, &session), fixture_bytes());

    std::fs::write(source.selected(), b"{}").unwrap();
    assert_eq!(raw(&hosted, &session), fixture_bytes());
    let changed = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-fresh-invalid",
    )
    .unwrap_err();
    assert_eq!(state(&changed), JobState::Failed);
    assert_eq!(
        failure_code(&changed).as_deref(),
        Some("icebergInvalidMetadata")
    );
    assert!(changed.result.is_none());
    assert_eq!(raw(&hosted, &session), fixture_bytes());

    std::fs::write(source.selected(), fixture_bytes()).unwrap();
    release_spawned_session(&hosted, &session);
    let (recovered, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-restored-after-release",
    )
    .unwrap();
    assert_eq!(raw(&hosted, &recovered), fixture_bytes());
    release_spawned_session(&hosted, &recovered);
}

#[test]
#[ignore = "needs a built iceberg-development Worker; exercises actual confined raw byte projections"]
fn iceberg_spawned_worker_preserves_literal_del_and_c1_bytes_across_raw_windows() {
    use prisena_model::document::LinkTarget;

    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    // Literal DEL/C1 are legal JSON string content. Do not serialize this
    // fixture through json!, which could conceal the original byte spelling.
    let mut bytes = br#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":-1,"vendor":""#.to_vec();
    bytes.push(0x7f);
    bytes.resize(8191, b'a');
    bytes.extend_from_slice("\u{0085}".as_bytes());
    bytes.extend_from_slice(br#""}"#);
    bytes.resize(2 * 8192 + 97, b' ');
    assert_eq!(&bytes[8191..8193], "\u{0085}".as_bytes());
    std::fs::write(source.selected(), &bytes).unwrap();
    let hosted = HostedPlugin::spawn("iceberg");
    let (session, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-literal-controls",
    )
    .unwrap();
    // All following windows must use the actual Worker's retained capture.
    std::fs::remove_file(source.selected()).unwrap();
    let mut start = 0;
    let mut recovered = Vec::new();
    for (end, hex) in [(8191, true), (16383, true), (16481, false)] {
        let reply: DocumentPageResultV1 = serde_json::from_value(hosted.project(
            "iceberg.raw.v1",
            &session,
            &serde_json::to_vec(&json!({"offset":start})).unwrap(),
        ))
        .unwrap();
        reply.validate().unwrap();
        assert_eq!(reply.page.id, format!("raw-{start}"));
        let navigation = reply
            .page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        for (label, expected) in [
            ("Window start byte", Value::count(start as u64)),
            ("Window end byte", Value::count(end as u64)),
            ("Total captured bytes", Value::bytes(bytes.len() as u64)),
        ] {
            assert!(
                navigation
                    .iter()
                    .any(|row| row.label == label && row.value == expected)
            );
        }
        let next = navigation
            .iter()
            .find(|row| row.label == "Next captured window");
        if end < bytes.len() {
            let Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } = &next.unwrap().value
            else {
                panic!("next window must retain a deferred Raw operation");
            };
            assert_eq!(page.load.function_id, "iceberg.raw");
            assert_eq!(page.load.request, json!({"offset":end}));
        } else {
            assert!(next.is_none());
        }
        let (title, language, text) = reply
            .page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Code {
                    title,
                    language,
                    text,
                    ..
                } => Some((title.as_deref(), language.as_str(), text)),
                _ => None,
            })
            .unwrap();
        let window = if hex {
            assert_eq!(title, Some("Captured bytes (hex)"));
            assert_eq!(language, "text");
            assert_eq!(text.len(), 2 * (end - start));
            assert!(text.len().is_multiple_of(2));
            if start == 8191 {
                assert_eq!(text.len(), prisena_model::document::MAX_CODE_BYTES);
            }
            text.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect::<Vec<_>>()
        } else {
            assert_eq!(title, Some("Original JSON bytes decoded as UTF-8"));
            assert_eq!(language, "json");
            text.as_bytes().to_vec()
        };
        assert_eq!(window.as_slice(), &bytes[start..end]);
        recovered.extend_from_slice(&window);
        start = end;
    }
    assert_eq!(recovered, bytes);
    release_spawned_session(&hosted, &session);
}

#[path = "iceberg_capture_tests.rs"]
mod complete_capture;

/// Forward only to the existing ordinary writer/source fixture; no native hook.
pub(super) fn ordinary_conformance(hosted: &HostedPlugin, function: &str) {
    complete_capture::ordinary_conformance(hosted, function)
}
