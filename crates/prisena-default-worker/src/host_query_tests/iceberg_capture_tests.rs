//! Real submitted TableRootWithMetadata Jobs. Explicit probe assembly only;
//! no product factory, Rows, native GUI or cold/bootstrap qualification.
use super::*;
use prisena_plugin_iceberg::capture_probe::{CaptureProbe, create, write_fixture};
use prisena_plugin_iceberg::snapshot_capture::{
    PublicationObserver, PublicationPoint, SnapshotPublicationFailure,
};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::table_source_test_support::ResourceDelta;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

struct CompleteSource {
    root: PathBuf,
    members: Vec<(u64, u64)>,
}
impl CompleteSource {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-iceberg-complete-host-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        write_fixture(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let members = ["selected.json", "list.avro", "manifest.avro"]
            .into_iter()
            .map(|v| {
                let v = std::fs::metadata(root.join("metadata").join(v)).unwrap();
                (v.dev(), v.ino())
            })
            .collect();
        Self { root, members }
    }
    fn selected(&self) -> PathBuf {
        self.root.join("metadata/selected.json")
    }
    fn descriptors(&self) -> usize {
        self.members
            .iter()
            .map(|&(dev, ino)| held_metadata_descriptors(dev, ino))
            .sum()
    }
}
impl Drop for CompleteSource {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn start(probe: Arc<CaptureProbe>, admission: Arc<SessionAdmission>) -> HostedPlugin {
    HostedPlugin::start_with_adapter("iceberg", move |_| create(admission, probe))
}
fn submit(hosted: &HostedPlugin, source: &CompleteSource, request: &str) -> (String, JobSnapshot) {
    hosted
        .workbench
        .accept_local_source(
            "iceberg.open.v1",
            request,
            LocalSourceSelection::TableRootWithMetadata {
                root: &source.root,
                metadata: &source.selected(),
            },
        )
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
    (job, terminal)
}
fn assert_failed(terminal: &JobSnapshot, probe: &CaptureProbe) {
    assert_eq!(state(terminal), JobState::Failed, "{terminal:?}");
    assert!(terminal.result.is_none());
    assert!(
        probe.take_lease().is_none(),
        "no covered Session was published"
    );
}
fn full(probe: &CaptureProbe) -> u64 {
    probe.policy().unwrap().process_retained_mib * 1024 * 1024
}
#[test]
fn complete_capture_success_keeps_same_physical_member_distinct_parents_and_original_alias_bill() {
    let source = CompleteSource::new();
    let bytes = std::fs::read(source.selected()).unwrap();
    assert_eq!(source.descriptors(), 0);
    let admission = Arc::new(SessionAdmission::default());
    let probe = Arc::new(CaptureProbe::default());
    let hosted = start(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "complete-actual-source");
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(
        result.private_result.is_empty(),
        "probe fabricates no Document"
    );
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let runtime = probe.runtime().unwrap();
    let progress = runtime.progress();
    assert!(progress.sealed);
    assert_eq!(progress.working_bytes, 0);
    assert_eq!(progress.outstanding_reservations, 0);
    let lease = probe.take_lease().unwrap();
    let snapshot = lease.snapshot();
    assert_eq!(snapshot.captured_metadata().unwrap(), bytes);
    assert_eq!(snapshot.occurrences().len(), 2);
    let a = &snapshot.occurrences()[0];
    let b = &snapshot.occurrences()[1];
    assert_eq!(a.member(), b.member());
    assert_eq!((a.parent_index(), b.parent_index()), (0, 1));
    assert_eq!(snapshot.parent(a).unwrap().added_snapshot_id, 99);
    assert_eq!(snapshot.parent(b).unwrap().added_snapshot_id, 98);
    assert_eq!(a.manifest().entries()[0].snapshot_id, Some(99));
    assert_eq!(b.manifest().entries()[0].snapshot_id, Some(98));
    assert_eq!(
        source.descriptors(),
        3,
        "one JSON/list/physical Manifest, despite two actual parents"
    );
    let billed = admission
        .retained_headroom(probe.policy().unwrap())
        .unwrap();
    assert!(billed < full(&probe));
    let entry = lease.entry(0, 0).unwrap();
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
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
    drop(lease);
    assert_eq!(entry.entry().snapshot_id, Some(99));
    assert_eq!(source.descriptors(), 3);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        billed
    );
    drop(entry);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}
#[test]
fn complete_capture_early_carrier_one_less_drops_payload_before_returning_independent_error() {
    let source = CompleteSource::new();
    let blocker = Arc::new(Mutex::new(None));
    drop(blocker.lock().unwrap());
    let held = blocker.clone();
    let observer: Arc<PublicationObserver> = Arc::new(move |point, runtime| {
        if point == PublicationPoint::BeforeFailureCarrier {
            let p = runtime.progress();
            let remaining = runtime.limits().accounted_high_water_bytes
                - p.retained_bytes
                - p.reserved_retained_bytes
                - p.working_bytes;
            *held.lock().unwrap() = Some(
                runtime
                    .reserve(ResourceDelta::default().working_bytes(
                        remaining - SnapshotPublicationFailure::carrier_working_bytes() + 1,
                    ))
                    .unwrap(),
            );
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-carrier-refused");
    assert_failed(&terminal, &probe);
    let error = probe.take_failure().unwrap();
    let runtime = probe.runtime().unwrap();
    assert_eq!(
        source.descriptors(),
        0,
        "uncallable original payload already dropped"
    );
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    assert!(
        runtime.progress().working_bytes > 0,
        "only the deliberate same-account blocker survives"
    );
    drop(blocker.lock().unwrap().take());
    assert_eq!(runtime.progress().working_bytes, 0);
    assert!(!runtime.progress().sealed);
    drop(error);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
}
#[test]
fn complete_capture_mid_retained_refusal_preserves_original_work_and_payload_until_error_drop() {
    let source = CompleteSource::new();
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let observer: Arc<PublicationObserver> = Arc::new(move |point, runtime| {
        if point == PublicationPoint::AfterRetainedPrepay {
            seen.store(true, Ordering::Release);
            assert!(runtime.progress().reserved_retained_bytes > 0);
            runtime.request_cancel();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-retained-cancel");
    assert_failed(&terminal, &probe);
    assert!(
        reached.load(Ordering::Acquire),
        "the targeted actual publication point executed"
    );
    let error = probe.take_failure().unwrap();
    let publication = error.publication_failure().unwrap();
    let original = probe.runtime().unwrap();
    assert!(
        std::ptr::eq(publication.original_runtime().limits(), original.limits()),
        "failure keeps the same original runtime account"
    );
    assert!(matches!(
        publication.runtime_failure(),
        Some(prisena_plugin_iceberg::capture_probe::CaptureFailure::Canceled)
    ));
    assert!(publication.source_failure().is_none());
    let runtime = probe.runtime().unwrap();
    assert!(!runtime.progress().sealed);
    assert!(runtime.progress().working_bytes > 0);
    assert_eq!(source.descriptors(), 3);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    drop(error);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    assert_eq!(source.descriptors(), 0);
}
#[test]
fn complete_capture_source_mutation_after_actual_covered_prepare_retains_original_bill_until_drop()
{
    use std::io::Write;
    let source = CompleteSource::new();
    let path = source.root.join("metadata/manifest.avro");
    let observed = Arc::new(SessionAdmission::default());
    let admission = observed.clone();
    let current: Arc<Mutex<std::sync::Weak<CaptureProbe>>> =
        Arc::new(Mutex::new(std::sync::Weak::new()));
    drop(current.lock().unwrap());
    let actual = current.clone();
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let observer: Arc<PublicationObserver> = Arc::new(move |point, runtime| {
        if point == PublicationPoint::AfterCoveredPrepare {
            seen.store(true, Ordering::Release);
            assert!(runtime.progress().working_bytes > 0);
            let probe = actual.lock().unwrap().upgrade().unwrap();
            let p = probe.policy().unwrap();
            assert!(observed.retained_headroom(p).unwrap() < p.process_retained_mib * 1024 * 1024);
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(b"x")
                .unwrap();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    *current.lock().unwrap() = Arc::downgrade(&probe);
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-covered-source-change");
    assert_failed(&terminal, &probe);
    assert!(
        reached.load(Ordering::Acquire),
        "the targeted actual publication point executed"
    );
    let error = probe.take_failure().unwrap();
    let publication = error.publication_failure().unwrap();
    let original = probe.runtime().unwrap();
    assert!(
        std::ptr::eq(publication.original_runtime().limits(), original.limits()),
        "failure keeps the same original runtime account"
    );
    assert_eq!(publication.source_failure().unwrap().code, "sourceChanged");
    assert!(publication.runtime_failure().is_none());
    assert!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap()
            < full(&probe),
        "original covered admission stays deducted while SourceChanged is held"
    );
    let runtime = probe.runtime().unwrap();
    assert!(!runtime.progress().sealed);
    assert!(runtime.progress().working_bytes > 0);
    assert_eq!(source.descriptors(), 3);
    assert!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap()
            < full(&probe)
    );
    drop(error);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}
#[test]
fn complete_capture_postseal_cancel_drops_whole_uncallable_publication_before_inline_error() {
    let source = CompleteSource::new();
    let observer: Arc<PublicationObserver> = Arc::new(|point, runtime| {
        if point == PublicationPoint::AfterSeal {
            let p = runtime.progress();
            assert!(p.sealed);
            assert_eq!(p.working_bytes, 0);
            assert_eq!(p.outstanding_reservations, 0);
            runtime.request_cancel();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-after-seal-cancel");
    assert_failed(&terminal, &probe);
    let error = probe.take_failure().unwrap();
    let runtime = probe.runtime().unwrap();
    let p = runtime.progress();
    assert!(p.sealed);
    assert_eq!(p.working_bytes, 0);
    assert_eq!(p.outstanding_reservations, 0);
    assert_eq!(
        source.descriptors(),
        0,
        "actual retained payload drops before the independent error escapes"
    );
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    drop(error);
}

#[test]
fn complete_capture_cancel_after_real_work_drain_drops_uncallable_retained_payload_before_seal_refusal()
 {
    let source = CompleteSource::new();
    let observer: Arc<PublicationObserver> = Arc::new(|point, runtime| {
        if point == PublicationPoint::AfterWorkDrain {
            let p = runtime.progress();
            assert!(!p.sealed);
            assert_eq!(
                p.working_bytes,
                SnapshotPublicationFailure::carrier_working_bytes(),
                "only the real temporary opaque Box owner remains"
            );
            assert_eq!(p.outstanding_reservations, 1);
            runtime.request_cancel();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "complete-drained-seal-refused");
    assert_failed(&terminal, &probe);
    let error = probe.take_failure().unwrap();
    let runtime = probe.runtime().unwrap();
    let p = runtime.progress();
    assert!(!p.sealed);
    assert_eq!(p.working_bytes, 0);
    assert_eq!(p.outstanding_reservations, 0);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    drop(error);
}

#[test]
fn row_capture_freezes_real_live_data_members_without_reading_bodies_or_opening_deleted_paths() {
    use datafusion::arrow::array::{Int64Array, StringArray};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::parquet::arrow::{ArrowWriter, PARQUET_FIELD_ID_META_KEY};
    use prisena_plugin_iceberg::capture_probe::{create_rows, write_row_fixture};
    use prisena_plugin_iceberg::row_runtime::MemberRole;
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "1".to_owned())].into()),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".to_owned())].into()),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(vec![1, 2])),
            Arc::new(StringArray::from(vec!["east", "west"])),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-iceberg-row-members-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    write_row_fixture(&root, &bytes, 2).unwrap();
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ]
    .into_iter()
    .map(|path| {
        let m = std::fs::metadata(root.join(path)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    let source = CompleteSource { root, members };
    assert!(!source.root.join("data/part-2.parquet").exists());
    let probe = Arc::new(CaptureProbe::default());
    let admission = Arc::new(SessionAdmission::default());
    let actual = probe.clone();
    let ledger = admission.clone();
    let hosted = HostedPlugin::start_with_adapter("iceberg", move |_| create_rows(ledger, actual));
    let (job, terminal) = submit(&hosted, &source, "actual-live-row-member-closure");
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let _ = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let runtime = probe.runtime().unwrap();
    let lease = probe.take_lease().unwrap();
    let snapshot = lease.snapshot();
    let rows = snapshot.row_members().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|v| v.role == MemberRole::Data && v.length == bytes.len() as u64)
    );
    assert_eq!(source.descriptors(), 5);
    for row in rows {
        let entry = &snapshot.occurrences()[row.occurrence].manifest().entries()[row.entry];
        assert!(entry.is_alive());
        assert_eq!(
            snapshot.source().member_size(row.member).unwrap(),
            entry.file_size_in_bytes()
        );
        assert_eq!(entry.record_count(), 2);
    }
    let metadata_bytes: [u64; 3] = ["selected.json", "list.avro", "manifest.avro"].map(|v| {
        std::fs::metadata(source.root.join("metadata").join(v))
            .unwrap()
            .len()
    });
    assert_eq!(
        runtime.progress().metadata_source_read_bytes,
        metadata_bytes.into_iter().sum::<u64>(),
        "only metadata bodies were captured; data files were observed/held"
    );
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(source.descriptors(), 5);
    drop(lease);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

fn descriptor_row_fixture(
    profile: prisena_plugin_iceberg::capture_probe::RowFixtureProfile,
) -> CompleteSource {
    use datafusion::arrow::array::Int64Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::parquet::arrow::ArrowWriter;
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
    let batch =
        RecordBatch::try_new(schema.clone(), vec![Arc::new(Int64Array::from(vec![1, 2]))]).unwrap();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-iceberg-role-descriptors-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    prisena_plugin_iceberg::capture_probe::write_row_fixture_profile(&root, &bytes, 2, profile)
        .unwrap();
    let root = root.canonicalize().unwrap();
    let mut paths = vec![
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ];
    if profile == prisena_plugin_iceberg::capture_probe::RowFixtureProfile::HistoricalSourcesData {
        paths.extend([
            "metadata/history-list.avro",
            "metadata/history-manifest.avro",
        ]);
    }
    let members = paths
        .into_iter()
        .map(|path| {
            let m = std::fs::metadata(root.join(path)).unwrap();
            (m.dev(), m.ino())
        })
        .collect();
    CompleteSource { root, members }
}
fn start_rows(probe: Arc<CaptureProbe>, admission: Arc<SessionAdmission>) -> HostedPlugin {
    HostedPlugin::start_with_adapter("iceberg", move |_| {
        prisena_plugin_iceberg::capture_probe::create_rows(admission, probe)
    })
}
#[test]
fn row_capture_binds_position_and_equality_delete_roles_without_reading_delete_bodies() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    use prisena_plugin_iceberg::row_runtime::MemberRole;
    for (profile, expected) in [
        (
            RowFixtureProfile::PositionDelete,
            MemberRole::PositionDelete,
        ),
        (
            RowFixtureProfile::EqualityDelete,
            MemberRole::EqualityDelete,
        ),
    ] {
        let source = descriptor_row_fixture(profile);
        let probe = Arc::new(CaptureProbe::default());
        let admission = Arc::new(SessionAdmission::default());
        let hosted = start_rows(probe.clone(), admission.clone());
        let (job, terminal) = submit(&hosted, &source, "held-delete-role-only");
        assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
        let _ = hosted.workbench.fetch_result(&job).unwrap().unwrap();
        let session = hosted
            .workbench
            .accept_decoded_result(&job, terminal.result.unwrap())
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        let lease = probe.take_lease().unwrap();
        assert!(
            lease
                .snapshot()
                .row_members()
                .unwrap()
                .iter()
                .all(|v| v.role == expected)
        );
        assert_eq!(lease.snapshot().row_members().unwrap().len(), 2);
        let metadata_bytes: u64 = ["selected.json", "list.avro", "manifest.avro"]
            .into_iter()
            .map(|p| {
                std::fs::metadata(source.root.join("metadata").join(p))
                    .unwrap()
                    .len()
            })
            .sum();
        assert_eq!(
            probe
                .runtime()
                .unwrap()
                .progress()
                .metadata_source_read_bytes,
            metadata_bytes
        );
        assert!(!source.root.join("data/part-2.parquet").exists());
        assert_eq!(source.descriptors(), 5);
        let (released, received) = std::sync::mpsc::sync_channel(1);
        probe.after_next_release(move || released.send(()).unwrap());
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(source.descriptors(), 5);
        drop(lease);
        assert_eq!(source.descriptors(), 0);
        assert_eq!(
            admission
                .retained_headroom(probe.policy().unwrap())
                .unwrap(),
            full(&probe)
        );
    }
}
#[test]
fn row_capture_refuses_a_shared_member_with_conflicting_delete_roles_and_a_wrong_extent() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    for (profile, reason) in [
        (
            RowFixtureProfile::ConflictingDeleteRoles,
            "conflicting live roles",
        ),
        (RowFixtureProfile::WrongExtent, "size differs"),
    ] {
        let source = descriptor_row_fixture(profile);
        let probe = Arc::new(CaptureProbe::default());
        let admission = Arc::new(SessionAdmission::default());
        let hosted = start_rows(probe.clone(), admission.clone());
        let (_, terminal) = submit(&hosted, &source, "held-row-identity-refusal");
        assert_failed(&terminal, &probe);
        let failure = probe.take_failure().unwrap();
        let cause = failure.capture_failure().unwrap();
        assert!(cause.to_string().contains(reason), "{cause}");
        assert!(!probe.runtime().unwrap().progress().sealed);
        drop(failure);
        assert_eq!(source.descriptors(), 0);
        assert_eq!(probe.runtime().unwrap().progress().working_bytes, 0);
        assert_eq!(
            admission
                .retained_headroom(probe.policy().unwrap())
                .unwrap(),
            full(&probe)
        );
    }
}
#[test]
fn row_capture_final_required_fence_checks_the_real_held_data_member() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    use std::io::Write;
    let source = descriptor_row_fixture(RowFixtureProfile::Data);
    let path = source.root.join("data/part-0.parquet");
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let observer: Arc<PublicationObserver> = Arc::new(move |point, _| {
        if point == PublicationPoint::AfterCoveredPrepare {
            seen.store(true, Ordering::Release);
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(b"changed")
                .unwrap();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start_rows(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "held-data-required-mutation");
    assert_failed(&terminal, &probe);
    assert!(
        reached.load(Ordering::Acquire),
        "the targeted actual publication point executed"
    );
    let failure = probe.take_failure().unwrap();
    let publication = failure.publication_failure().unwrap();
    let original = probe.runtime().unwrap();
    assert!(
        std::ptr::eq(publication.original_runtime().limits(), original.limits()),
        "failure keeps the same original runtime account"
    );
    assert_eq!(publication.source_failure().unwrap().code, "sourceChanged");
    assert!(publication.runtime_failure().is_none());
    assert!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap()
            < full(&probe),
        "original covered admission stays deducted while SourceChanged is held"
    );
    assert!(!probe.runtime().unwrap().progress().sealed);
    assert_eq!(
        source.descriptors(),
        5,
        "the original owning failure retains its real data descriptors"
    );
    drop(failure);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}
#[test]
fn row_retained_transition_refusal_holds_the_original_reference_vec_and_work_until_last_drop() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    let source = descriptor_row_fixture(RowFixtureProfile::Data);
    let reached = Arc::new(AtomicBool::new(false));
    let seen = reached.clone();
    let observer: Arc<PublicationObserver> = Arc::new(move |point, runtime| {
        if point == PublicationPoint::AfterRetainedPrepay {
            seen.store(true, Ordering::Release);
            assert!(runtime.progress().reserved_retained_bytes > 0);
            runtime.request_cancel();
        }
        Ok(())
    });
    let probe = Arc::new(CaptureProbe::new(Some(observer)));
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start_rows(probe.clone(), admission.clone());
    let (_, terminal) = submit(&hosted, &source, "held-row-retained-transfer-refusal");
    assert_failed(&terminal, &probe);
    assert!(
        reached.load(Ordering::Acquire),
        "the targeted actual publication point executed"
    );
    let failure = probe.take_failure().unwrap();
    let publication = failure.publication_failure().unwrap();
    let original = probe.runtime().unwrap();
    assert!(
        std::ptr::eq(publication.original_runtime().limits(), original.limits()),
        "failure keeps the same original runtime account"
    );
    assert!(matches!(
        publication.runtime_failure(),
        Some(prisena_plugin_iceberg::capture_probe::CaptureFailure::Canceled)
    ));
    assert!(publication.source_failure().is_none());
    let runtime = probe.runtime().unwrap();
    assert!(!runtime.progress().sealed);
    assert!(runtime.progress().working_bytes > 0);
    assert_eq!(source.descriptors(), 5);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
    drop(failure);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
}

#[test]
fn row_closure_preserves_both_real_parents_of_one_manifest_and_reuses_two_data_descriptors() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    let source = descriptor_row_fixture(RowFixtureProfile::RepeatedParentData);
    let probe = Arc::new(CaptureProbe::default());
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start_rows(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "two-actual-row-manifest-parents");
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let _ = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let lease = probe.take_lease().unwrap();
    let snapshot = lease.snapshot();
    let occurrences = snapshot.occurrences();
    assert_eq!(occurrences.len(), 2);
    assert_eq!(occurrences[0].member(), occurrences[1].member());
    assert_eq!(
        (occurrences[0].parent_index(), occurrences[1].parent_index()),
        (0, 1)
    );
    assert_eq!(
        snapshot.parent(&occurrences[0]).unwrap().added_snapshot_id,
        99
    );
    assert_eq!(
        snapshot.parent(&occurrences[1]).unwrap().added_snapshot_id,
        98
    );
    assert_eq!(
        (
            occurrences[0].manifest().entries()[0].snapshot_id,
            occurrences[1].manifest().entries()[0].snapshot_id
        ),
        (Some(99), Some(98))
    );
    assert_eq!(
        (
            occurrences[0].manifest().entries()[0].sequence_number,
            occurrences[1].manifest().entries()[0].sequence_number
        ),
        (Some(7), Some(6))
    );
    let rows = snapshot.row_members().unwrap();
    assert_eq!(rows.len(), 4);
    for entry in 0..2 {
        let a = rows
            .iter()
            .find(|v| v.occurrence == 0 && v.entry == entry)
            .unwrap();
        let b = rows
            .iter()
            .find(|v| v.occurrence == 1 && v.entry == entry)
            .unwrap();
        assert_eq!((a.member, a.length, a.role), (b.member, b.length, b.role));
    }
    assert_eq!(
        source.descriptors(),
        5,
        "three metadata plus exactly two held data descriptors"
    );
    let metadata_bytes: u64 = ["selected.json", "list.avro", "manifest.avro"]
        .into_iter()
        .map(|p| {
            std::fs::metadata(source.root.join("metadata").join(p))
                .unwrap()
                .len()
        })
        .sum();
    assert_eq!(
        probe
            .runtime()
            .unwrap()
            .progress()
            .metadata_source_read_bytes,
        metadata_bytes
    );
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(source.descriptors(), 5);
    drop(lease);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}
#[test]
fn current_row_capture_does_not_open_missing_historical_lists_or_data() {
    use prisena_plugin_iceberg::capture_probe::RowFixtureProfile;
    let source = descriptor_row_fixture(RowFixtureProfile::HistoricalSourcesData);
    assert!(
        !source
            .root
            .join("metadata/missing-history-list.avro")
            .exists()
    );
    assert!(
        !source
            .root
            .join("data/missing-historical-body.parquet")
            .exists()
    );
    let probe = Arc::new(CaptureProbe::default());
    let admission = Arc::new(SessionAdmission::default());
    let hosted = start_rows(probe.clone(), admission.clone());
    let (job, terminal) = submit(&hosted, &source, "current-with-missing-historical-sources");
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let _ = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let lease = probe.take_lease().unwrap();
    assert_eq!(
        lease.snapshot().selection(),
        prisena_plugin_iceberg::snapshot_capture::CapturedSelection::Snapshot(99)
    );
    assert_eq!(lease.snapshot().table_metadata().snapshots().count(), 3);
    assert_eq!(lease.snapshot().occurrences().len(), 1);
    assert_eq!(lease.snapshot().row_members().unwrap().len(), 2);
    assert_eq!(source.descriptors(), 5);
    for &(dev, ino) in &source.members[5..] {
        assert_eq!(
            held_metadata_descriptors(dev, ino),
            0,
            "unselected actual historical files were never opened"
        );
    }
    let metadata_bytes: u64 = ["selected.json", "list.avro", "manifest.avro"]
        .into_iter()
        .map(|p| {
            std::fs::metadata(source.root.join("metadata").join(p))
                .unwrap()
                .len()
        })
        .sum();
    assert_eq!(
        probe
            .runtime()
            .unwrap()
            .progress()
            .metadata_source_read_bytes,
        metadata_bytes,
        "only the selected current recipe consumed metadata source bytes"
    );
    let (released, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || released.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(source.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[path = "iceberg_ready_read_tests.rs"]
mod ready_reads;

#[path = "iceberg_captured_document_tests.rs"]
mod captured_document;

#[path = "iceberg_normal_metadata_tests.rs"]
mod normal_metadata;

/// Forward only to the existing ordinary writer/source fixture; no native hook.
pub(super) fn ordinary_conformance(hosted: &HostedPlugin, function: &str) {
    ready_reads::ordinary_conformance(hosted, function)
}
