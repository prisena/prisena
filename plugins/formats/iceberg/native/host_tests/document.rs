//! Real Host-delivered root-plus-metadata grants and the compiled JSON adapter.
//! These source tests use the in-process Host path and the actual SDK probes.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use datafusion::arrow::record_batch::RecordBatch;
use prisena_core::{
    FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, SessionReferenceKind,
};
use prisena_format_plugin_contract::WorkerJobSettingsV1;
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1};
use prisena_plugin_harness::{decode_frame, state};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, RECORDED_MODIFIED_MILLIS, failure_code, fixture,
};

pub(crate) static NEXT: AtomicU64 = AtomicU64::new(1);
pub(crate) struct Source {
    pub(crate) root: PathBuf,
}
impl Source {
    pub(crate) fn new() -> Self {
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
    pub(crate) fn selected(&self) -> PathBuf {
        self.root.join("metadata/selected.json")
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
pub(crate) fn fixture_bytes() -> &'static [u8] {
    include_bytes!("../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json")
}

pub(crate) const FIXTURE_NAME: &str = "iceberg-json-v2";

/// Copy only the two tracked JSON members into the recorder's neutral root.
/// The selected member remains explicit; the latest-looking companion is never
/// discovered or selected by the adapter. Source witnesses remain real.
pub(crate) fn recording() -> (PathBuf, PathBuf) {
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

pub(crate) fn open(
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
pub(crate) fn open_payload(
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
pub(crate) fn raw(hosted: &HostedPlugin, session: &str) -> Vec<u8> {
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

#[path = "complete_capture.rs"]
pub(crate) mod complete_capture;
