//! Real submitted TableRoot Jobs through the one native Open body. The strict
//! factory is explicit test machinery; this unadmitted metadata fixture keeps
//! its normal-factory metadata-only compatibility path.

use std::mem::size_of;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use prisena_core::{FormatJobTarget, LocalSourceSelection, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::OpenDocumentResultV1;
use prisena_plugin_delta::RowSourceProbeObserver;
use prisena_plugin_harness::state;
use serde_json::{Value as Json, json};

use super::checkpoint_fixtures;
use super::fixtures::{Source, add, metadata, ndjson, open_table, parquet, projected};
use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

fn strict(observer: Option<RowSourceProbeObserver>) -> HostedPlugin {
    HostedPlugin::start_with_adapter("delta", move |_metadata_adapter| {
        prisena_plugin_delta::create_strict_row_source_probe_with_observer(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            observer,
        )
    })
}
fn open(hosted: &HostedPlugin, source: &Source, id: &str) -> (String, OpenDocumentResultV1) {
    let (session, bytes) = open_table(hosted, &source.root, id, b"{}").unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    document.validate().unwrap();
    assert!(document.overview.query_tables.is_empty());
    assert_eq!(
        hosted.describes_function("delta.query"),
        cfg!(feature = "query")
    );
    assert!(hosted.describes_function("delta.preview"));
    (session, document)
}
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
}
fn count(path: &Path) -> usize {
    source_descriptor_count::<8>(path)
}
fn wait_closed(path: &Path) {
    let end = Instant::now() + Duration::from_secs(10);
    while count(path) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(count(path), 0, "actual source descriptors released");
}
fn failed(hosted: &HostedPlugin, source: &Source, id: &str, code: &str) {
    let terminal = open_table(hosted, &source.root, id, b"{}").unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some(code),
        "{terminal:?}"
    );
    assert!(terminal.result.is_none());
}

#[test]
fn delta_strict_source_closure_binds_only_active_adds_and_keeps_normal_factory_metadata_only() {
    let source = Source::new();
    let retired = source.root.join("region=east/part-00000.parquet");
    let active = source.root.join("region=west/part-00001.parquet");
    let normal = HostedPlugin::start("delta");
    let (metadata, metadata_document) = open(&normal, &source, "metadata-unchanged");
    assert!(
        metadata_document
            .overview
            .source_revision
            .starts_with("rev·delta-replay-v1·")
    );
    assert_eq!(count(&active), 0);
    let strict = strict(None);
    let (session, document) = open(&strict, &source, "strict-current-add");
    assert!(
        document
            .overview
            .source_revision
            .starts_with("rev·delta-held-source-v1·")
    );
    assert_eq!(count(&active), 1);
    assert_eq!(count(&retired), 0, "a tombstoned Add is never a row source");
    for _ in 0..3 {
        projected(&strict, &session, "delta.files.v1", json!({}));
        assert_eq!(count(&active), 1);
    }
    release(&strict, &session);
    wait_closed(&active);
    release(&normal, &metadata);
}

#[test]
fn delta_strict_source_closure_accepts_real_v2_partitioned_evolved_recipe_and_stable_revision() {
    let source = Source::checkpoint();
    let east = source.root.join("region=east/part-base.parquet");
    let west = source.root.join("region=west/part-tail.parquet");
    let hosted = strict(None);
    let (first, one) = open(&hosted, &source, "strict-checkpoint-first");
    let (second, two) = open(&hosted, &source, "strict-checkpoint-second");
    assert_eq!(one.overview.source_revision, two.overview.source_revision);
    assert_eq!(count(&east), 2);
    assert_eq!(count(&west), 2);
    let checkpoint = projected(&hosted, &first, "delta.checkpoint.v1", json!({}));
    assert!(!checkpoint.blocks.is_empty());
    release(&hosted, &first);
    release(&hosted, &second);
    wait_closed(&east);
    wait_closed(&west);
}

#[test]
fn delta_strict_missing_member_aborts_after_real_bound_prefix_while_metadata_open_still_succeeds() {
    let source = Source::checkpoint();
    let east = source.root.join("region=east/part-base.parquet");
    let west = source.root.join("region=west/part-tail.parquet");
    std::fs::remove_file(&west).unwrap();
    let normal = HostedPlugin::start("delta");
    let (session, _) = open(&normal, &source, "metadata-with-absent-data");
    assert_eq!(count(&east), 0);
    let binds = Arc::new(AtomicU64::new(0));
    let observed = binds.clone();
    let hosted = strict(Some(Arc::new(move |completed| {
        observed.store(completed as u64, Ordering::Release);
        Ok(())
    })));
    failed(&hosted, &source, "strict-absent-data", "sourceTreeNotFound");
    assert_eq!(
        binds.load(Ordering::Acquire),
        1,
        "real prefix was held before absence"
    );
    wait_closed(&east);
    release(&normal, &session);
}

#[test]
fn delta_strict_known_unsupported_metadata_declines_before_any_data_bind() {
    let source = Source::new();
    let active = source.root.join("region=west/part-00001.parquet");
    std::fs::remove_file(&active).unwrap();
    let actions = std::fs::read_to_string(source.log(0)).unwrap().lines().map(|line| {
        let mut value: Json = serde_json::from_str(line).unwrap();
        if value.get("protocol").is_some() {
            value = json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["unknownReaderFeature"],"writerFeatures":["unknownReaderFeature"]}});
        }
        value
    }).collect::<Vec<_>>();
    std::fs::write(source.log(0), ndjson(&actions)).unwrap();
    let binds = Arc::new(AtomicU64::new(0));
    let observed = binds.clone();
    let hosted = strict(Some(Arc::new(move |_| {
        observed.fetch_add(1, Ordering::AcqRel);
        Ok(())
    })));
    let (session, document) = open(&hosted, &source, "unsupported-stays-metadata");
    assert!(
        document
            .overview
            .source_revision
            .starts_with("rev·delta-replay-v1·")
    );
    assert_eq!(binds.load(Ordering::Acquire), 0);
    assert_eq!(count(&active), 0);
    release(&hosted, &session);
}

#[test]
fn delta_strict_in_place_data_change_after_prefix_is_refused_by_actual_final_capture_fence() {
    let source = Source::checkpoint();
    let east = source.root.join("region=east/part-base.parquet");
    let west = source.root.join("region=west/part-tail.parquet");
    let mutate = east.clone();
    let hosted = strict(Some(Arc::new(move |completed| {
        if completed == 1 {
            let mut bytes =
                std::fs::read(&mutate).map_err(|_| AdapterFailure::new("testIo", "read"))?;
            bytes[4] ^= 1;
            std::fs::write(&mutate, bytes).map_err(|_| AdapterFailure::new("testIo", "write"))?;
        }
        Ok(())
    })));
    failed(&hosted, &source, "strict-mutated-prefix", "sourceChanged");
    wait_closed(&east);
    wait_closed(&west);
}

#[derive(Default)]
struct BindGate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl BindGate {
    fn after_first(&self) -> Result<(), AdapterFailure> {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(10), |state| !state.1)
            .unwrap();
        if timeout.timed_out() && !state.1 {
            return Err(AdapterFailure::new("testTimeout", "bound-prefix"));
        }
        Ok(())
    }
    fn wait_entered(&self) {
        let state = self.state.lock().unwrap();
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(10), |state| !state.0)
            .unwrap();
        let entered = state.0;
        drop(state);
        assert!(!timeout.timed_out() || entered, "actual prefix bound");
    }
    fn release(&self) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .1 = true;
        self.changed.notify_all();
    }
}
struct ReleaseBindGate(Arc<BindGate>);
impl Drop for ReleaseBindGate {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[test]
fn delta_strict_actual_job_cancel_after_bound_prefix_releases_sources_and_recovers() {
    let source = Source::checkpoint();
    let east = source.root.join("region=east/part-base.parquet");
    let west = source.root.join("region=west/part-tail.parquet");
    let gate = Arc::new(BindGate::default());
    let observed = gate.clone();
    let first = Arc::new(AtomicBool::new(true));
    let once = first.clone();
    let hosted = strict(Some(Arc::new(move |completed| {
        if completed == 1 && once.swap(false, Ordering::AcqRel) {
            observed.after_first()?;
        }
        Ok(())
    })));
    // Drops before HostedPlugin on assertion unwind, so its runtime cannot wait
    // for a test-owned release that was declared before the runtime itself.
    let release_on_unwind = ReleaseBindGate(gate.clone());
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            "cancel-bound-prefix",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "cancel-bound-prefix".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    gate.wait_entered();
    assert_eq!(count(&east), 1);
    assert_eq!(count(&west), 0);
    hosted.workbench.cancel_job(&job).unwrap();
    gate.release();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(terminal.result.is_none());
    wait_closed(&east);
    wait_closed(&west);
    let (session, _) = open(&hosted, &source, "strict-recovery");
    release(&hosted, &session);
    wait_closed(&east);
    wait_closed(&west);
    drop(release_on_unwind);
}

/// Separate finite stack inventory for the native128-member policy proof.
/// Existing smaller descriptor probes and their32-entry assertions stay intact.
pub(super) fn source_descriptor_count<const N: usize>(root: &Path) -> usize {
    use std::os::unix::ffi::OsStrExt;
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 1024];
    let capacity = std::mem::size_of_val(&descriptors);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete process FD inventory"
    );
    let mut matched = [-1_i32; N];
    let mut count = 0;
    let root = root.as_os_str().as_bytes();
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut path = [0_i8; libc::MAXPATHLEN as usize];
        if unsafe { libc::fcntl(descriptor.proc_fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
            continue;
        }
        let path = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) }.to_bytes();
        if path == root || path.starts_with(root) && path.get(root.len()) == Some(&b'/') {
            assert!(count < matched.len(), "native closure inventory ceiling");
            assert!(
                !matched[..count].contains(&descriptor.proc_fd),
                "descriptor inventory is unique"
            );
            matched[count] = descriptor.proc_fd;
            count += 1;
        }
    }
    count
}
fn many_adds(source: &Source, count: usize) {
    std::fs::remove_file(source.log(1)).unwrap();
    std::fs::create_dir(source.root.join("data")).unwrap();
    let bytes = parquet(&[1], "east", false);
    let mut actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(false),
    ];
    for index in 0..count {
        let relative = format!("data/part-{index:03}.parquet");
        std::fs::write(source.root.join(&relative), &bytes).unwrap();
        actions.push(add(&relative, bytes.len(), "east", 1, 1, 1));
    }
    std::fs::write(source.log(0), ndjson(&actions)).unwrap();
}

#[test]
fn delta_strict_joint128_member133_descriptor_profile_admits_exact_and_refuses_one_more() {
    let exact = Source::new();
    many_adds(&exact, 127); // one selected JSON +127 active data =128 joint members
    let data = exact.root.join("data");
    let observation = data.clone();
    let observed = Arc::new(AtomicU64::new(0));
    let maximum = observed.clone();
    let hosted = strict(Some(Arc::new(move |completed| {
        if completed == 127 {
            maximum.store(
                source_descriptor_count::<160>(&observation) as u64,
                Ordering::Release,
            );
        }
        Ok(())
    })));
    let (session, _) = open(&hosted, &exact, "strict-joint-exact");
    assert_eq!(observed.load(Ordering::Acquire), 127);
    assert_eq!(source_descriptor_count::<160>(&data), 127);
    release(&hosted, &session);
    let end = Instant::now() + Duration::from_secs(10);
    while source_descriptor_count::<160>(&data) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(source_descriptor_count::<160>(&data), 0);
    let over = Source::new();
    many_adds(&over, 128);
    failed(&hosted, &over, "strict-joint-over", "tableInputMemberLimit");
    assert_eq!(
        source_descriptor_count::<160>(&over.root.join("data")),
        0,
        "joint count refuses before data opens"
    );
}

#[test]
fn delta_strict_source_revision_changes_for_a_new_held_data_object_without_changing_metadata() {
    let source = Source::new();
    let active = source.root.join("region=west/part-00001.parquet");
    let hosted = strict(None);
    let (first, one) = open(&hosted, &source, "strict-before-data-replacement");
    let replacement = source.root.join("replacement.parquet");
    std::fs::copy(&active, &replacement).unwrap();
    std::fs::rename(&replacement, &active).unwrap();
    let (second, two) = open(&hosted, &source, "strict-after-data-replacement");
    assert_ne!(one.overview.source_revision, two.overview.source_revision);
    // No row was read. The difference is the actual new held object's witness,
    // not an invented content hash or a successful scan against the old hold.
    release(&hosted, &first);
    release(&hosted, &second);
    wait_closed(&active);
}

#[test]
fn delta_strict_discovery_hint_updates_do_not_change_the_frozen_recipe_source_revision() {
    let source = Source::new();
    let hint = source.root.join("_delta_log/_last_checkpoint");
    std::fs::write(&hint, br#"{"version":0,"size":1}"#).unwrap();
    let hosted = strict(None);
    let (first, one) = open(&hosted, &source, "strict-first-hint");
    std::fs::write(&hint, br#"{"version":0,"size":2}"#).unwrap();
    let (second, two) = open(&hosted, &source, "strict-second-hint");
    assert_eq!(one.overview.source_revision, two.overview.source_revision);
    let before = hosted.project("delta.files.v1", &first, b"{}");
    std::fs::write(
        source.log(2),
        ndjson(&[json!({"commitInfo":{"operation":"WRITE"}})]),
    )
    .unwrap();
    assert_eq!(hosted.project("delta.files.v1", &first, b"{}"), before);
    release(&hosted, &first);
    release(&hosted, &second);
}

#[test]
fn delta_strict_data_member_size_or_role_failure_never_falls_back_to_metadata() {
    let source = Source::new();
    let hosted = strict(None);
    let active = source.root.join("region=west/part-00001.parquet");
    let bytes = std::fs::read(&active).unwrap();
    std::fs::write(&active, &bytes[..bytes.len() - 1]).unwrap();
    failed(&hosted, &source, "strict-data-size", "sourceChanged");
    wait_closed(&active);
    let actions = std::fs::read_to_string(source.log(1))
        .unwrap()
        .lines()
        .map(|line| {
            let mut value: Json = serde_json::from_str(line).unwrap();
            if value.get("add").is_some() {
                value["add"]["path"] = json!("_delta_log/data.parquet");
            }
            value
        })
        .collect::<Vec<_>>();
    std::fs::write(source.log(1), ndjson(&actions)).unwrap();
    failed(
        &hosted,
        &source,
        "strict-data-metadata-role",
        "sourceOutsideScope",
    );
}

#[test]
fn delta_strict_prefix_original_failure_is_preserved_and_never_published_as_metadata() {
    let source = Source::checkpoint();
    let east = source.root.join("region=east/part-base.parquet");
    let west = source.root.join("region=west/part-tail.parquet");
    let hosted = strict(Some(Arc::new(|completed| {
        assert_eq!(completed, 1);
        Err(AdapterFailure::new(
            "originalBoundFailure",
            "original-prefix",
        ))
    })));
    failed(
        &hosted,
        &source,
        "strict-original-prefix-error",
        "originalBoundFailure",
    );
    wait_closed(&east);
    wait_closed(&west);
}

fn append_source_alias_add(source: &Source, version: u64, relative: &str, bytes: u64) {
    let mut tail = std::fs::read(source.log(version)).unwrap();
    assert_eq!(tail.last(), Some(&b'\n'));
    tail.extend(ndjson(&[add(relative, bytes as usize, "west", 1, 1, 1)]));
    std::fs::write(source.log(version), tail).unwrap();
}

/// Inspect descriptor identity without resolving a path or opening another FD.
/// This also sees a hardlink descriptor whose F_GETPATH chooses its other name.
fn inode_descriptor_count(identity: (u64, u64)) -> usize {
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 1024];
    let capacity = std::mem::size_of_val(&descriptors);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete process FD inventory"
    );
    let mut count = 0;
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(descriptor.proc_fd, metadata.as_mut_ptr()) } != 0 {
            continue;
        }
        let metadata = unsafe { metadata.assume_init() };
        if (metadata.st_dev as u64, metadata.st_ino) == identity {
            count += 1;
        }
    }
    count
}
fn wait_inode_closed(identity: (u64, u64)) {
    let end = Instant::now() + Duration::from_secs(10);
    while inode_descriptor_count(identity) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        inode_descriptor_count(identity),
        0,
        "all alias/metadata descriptors close"
    );
}
fn reject_metadata_hardlink(
    source: &Source,
    version: u64,
    metadata_relative: &str,
    expected_prefix: u64,
) {
    use std::os::unix::fs::MetadataExt;
    let metadata_path = source.root.join(metadata_relative);
    let original = std::fs::metadata(&metadata_path).unwrap();
    let identity = (original.dev(), original.ino());
    assert_eq!(inode_descriptor_count(identity), 0);
    let alias = "zz-metadata-alias.parquet";
    std::fs::hard_link(&metadata_path, source.root.join(alias)).unwrap();
    let linked = std::fs::metadata(source.root.join(alias)).unwrap();
    assert_eq!(
        (linked.dev(), linked.ino()),
        identity,
        "genuine native object alias"
    );
    append_source_alias_add(source, version, alias, linked.len());
    let binds = Arc::new(AtomicU64::new(0));
    let observed = binds.clone();
    let hosted = strict(Some(Arc::new(move |completed| {
        observed.store(completed as u64, Ordering::Release);
        Ok(())
    })));
    failed(
        &hosted,
        source,
        "strict-metadata-hardlink",
        "sourceOutsideScope",
    );
    assert_eq!(
        binds.load(Ordering::Acquire),
        expected_prefix,
        "only genuine data prefixes bind"
    );
    wait_inode_closed(identity);
    for relative in [
        "region=east/part-base.parquet",
        "region=west/part-tail.parquet",
        "region=west/part-00001.parquet",
    ] {
        wait_closed(&source.root.join(relative));
    }
}

#[test]
fn delta_strict_reserved_directory_case_alias_is_refused_before_data_binding() {
    use std::os::unix::fs::MetadataExt;
    let mut actual_aliases = 0;
    for directory in ["_DELTA_LOG", "_Delta_Log"] {
        let source = Source::checkpoint();
        let target = source.root.join(checkpoint_fixtures::SIDECAR);
        let original = std::fs::metadata(&target).unwrap();
        let relative = checkpoint_fixtures::SIDECAR
            .strip_prefix("_delta_log/")
            .unwrap();
        let alias = format!("{directory}/{relative}");
        let Ok(aliased) = std::fs::metadata(source.root.join(&alias)) else {
            continue; // This branch needs an actual case-insensitive volume.
        };
        if (aliased.dev(), aliased.ino()) != (original.dev(), original.ino()) {
            continue;
        }
        actual_aliases += 1;
        append_source_alias_add(&source, 9, &alias, aliased.len());
        let binds = Arc::new(AtomicU64::new(0));
        let observed = binds.clone();
        let hosted = strict(Some(Arc::new(move |_| {
            observed.fetch_add(1, Ordering::AcqRel);
            Ok(())
        })));
        failed(&hosted, &source, "strict-case-alias", "sourceOutsideScope");
        assert_eq!(
            binds.load(Ordering::Acquire),
            0,
            "reserved aliases refuse before data opens"
        );
        wait_inode_closed((original.dev(), original.ino()));
    }
    if actual_aliases == 0 {
        eprintln!("case-sensitive filesystem: actual reserved-directory alias branch unavailable");
    }
}

#[test]
fn delta_strict_log_metadata_hardlink_is_refused_after_real_data_prefix() {
    let source = Source::new();
    reject_metadata_hardlink(&source, 1, "_delta_log/00000000000000000000.json", 1);
}

#[test]
fn delta_strict_checkpoint_root_hardlink_is_refused_after_real_data_prefix() {
    let source = Source::checkpoint();
    reject_metadata_hardlink(&source, 9, checkpoint_fixtures::JSON_ROOT, 2);
}

#[test]
fn delta_strict_checkpoint_sidecar_hardlink_is_refused_after_real_data_prefix() {
    let source = Source::checkpoint();
    reject_metadata_hardlink(&source, 9, checkpoint_fixtures::SIDECAR, 2);
}

#[test]
fn delta_strict_discovery_hint_hardlink_is_refused_after_real_data_prefix() {
    let source = Source::new();
    std::fs::write(
        source.root.join("_delta_log/_last_checkpoint"),
        br#"{"version":0,"size":1}"#,
    )
    .unwrap();
    reject_metadata_hardlink(&source, 1, "_delta_log/_last_checkpoint", 1);
}

#[test]
fn delta_strict_distinct_data_paths_may_share_one_inode_without_metadata_aliases() {
    use std::os::unix::fs::MetadataExt;
    let source = Source::new();
    let original = source.root.join("region=west/part-00001.parquet");
    let metadata = std::fs::metadata(&original).unwrap();
    let identity = (metadata.dev(), metadata.ino());
    let alias = "zz-data-alias.parquet";
    std::fs::hard_link(&original, source.root.join(alias)).unwrap();
    append_source_alias_add(&source, 1, alias, metadata.len());
    let hosted = strict(None);
    let (session, _) = open(&hosted, &source, "strict-distinct-data-hardlinks");
    assert_eq!(
        inode_descriptor_count(identity),
        2,
        "two genuine data paths retain their own held IDs"
    );
    release(&hosted, &session);
    wait_inode_closed(identity);
}

#[test]
fn delta_strict_reserved_case_component_refuses_role_before_missing_member_acquisition() {
    let source = Source::new();
    let reserved = "_DELTA_LOG/not-a-data-member.parquet";
    assert!(!source.root.join(reserved).exists());
    let actions = std::fs::read_to_string(source.log(1))
        .unwrap()
        .lines()
        .map(|line| {
            let mut value: Json = serde_json::from_str(line).unwrap();
            if value.get("add").is_some() {
                value["add"]["path"] = json!(reserved);
            }
            value
        })
        .collect::<Vec<_>>();
    std::fs::write(source.log(1), ndjson(&actions)).unwrap();
    let hosted = strict(None);
    // Acquisition would return sourceTreeNotFound. The role check must win
    // before asking the native walker to resolve this missing reserved member.
    failed(
        &hosted,
        &source,
        "strict-case-before-acquisition",
        "sourceOutsideScope",
    );
}
