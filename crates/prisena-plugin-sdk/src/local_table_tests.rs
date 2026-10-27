//! SDK capture/accounting proofs over real disposable descriptors. Native
//! confinement/descriptor-lane authority remains the runtime's separate proof.
use super::*;
use prisena_capture::CaptureLimits;
use prisena_format_worker_runtime::{LocalSourceDirectoryEntry, LocalSourceEntryKind};
use std::fs::{self, File};
use std::sync::atomic::{AtomicBool, AtomicUsize};

struct Fixture {
    root: PathBuf,
    live: AtomicBool,
    opens: AtomicUsize,
    lists: AtomicUsize,
}
impl Fixture {
    fn new() -> Arc<Self> {
        let root = std::env::temp_dir().join(format!(
            "prisena-sdk-table-{}-{}",
            std::process::id(),
            NEXT_INPUT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("log")).unwrap();
        Arc::new(Self {
            root,
            live: AtomicBool::new(true),
            opens: AtomicUsize::new(0),
            lists: AtomicUsize::new(0),
        })
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.root.join(name), bytes).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl SourceAccess for Fixture {
    fn check(&self) -> Result<(), AdapterFailure> {
        if self.live.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(failure("sourceReleased"))
        }
    }
    fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure> {
        gate(self, check)?;
        self.opens.fetch_add(1, Ordering::Relaxed);
        let path = self.root.join(path);
        let metadata = fs::symlink_metadata(&path).map_err(|_| failure("sourceTreeNotFound"))?;
        if !metadata.is_file() {
            return Err(failure("sourceChanged"));
        }
        let source = LocalSource::for_tests(File::open(&path).unwrap(), path);
        gate(self, check)?;
        Ok(source)
    }
    fn list(
        &self,
        path: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
        check: Check<'_>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        gate(self, check)?;
        self.lists.fetch_add(1, Ordering::Relaxed);
        let path = match path {
            LocalSourceDirectory::Root => self.root.clone(),
            LocalSourceDirectory::Descendant(path) => self.root.join(path),
        };
        let before = witness(&fs::metadata(&path).unwrap());
        let mut entries = Vec::new();
        let mut raw_entries = 2;
        for entry in fs::read_dir(&path).unwrap() {
            gate(self, check)?;
            raw_entries += 1;
            if raw_entries > limits.raw_entries {
                return Err(failure("sourceTreeEntryLimit"));
            }
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let metadata = fs::symlink_metadata(entry.path()).unwrap();
            let kind = if metadata.is_file() {
                LocalSourceEntryKind::File
            } else if metadata.is_dir() {
                LocalSourceEntryKind::Directory
            } else {
                return Err(failure("sourceChanged"));
            };
            entries.push(LocalSourceDirectoryEntry {
                name,
                kind,
                witness: witness(&metadata),
            });
        }
        if raw_entries > limits.raw_entries {
            return Err(failure("sourceTreeEntryLimit"));
        }
        entries.sort_unstable_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        let retained_bytes = entries.capacity() * size_of::<LocalSourceDirectoryEntry>()
            + entries
                .iter()
                .map(|entry| entry.name.capacity())
                .sum::<usize>();
        if retained_bytes > limits.retained_bytes {
            return Err(failure("sourceTreeByteLimit"));
        }
        gate(self, check)?;
        if witness(&fs::metadata(&path).unwrap()) != before {
            return Err(failure("sourceChanged"));
        }
        Ok(LocalSourceDirectoryListing {
            witness: before,
            entries,
            raw_entries,
            retained_bytes,
        })
    }
    fn retained_bytes(&self) -> u64 {
        (size_of::<Self>() + self.root.capacity() + 2 * size_of::<usize>()) as u64
    }
}
fn runtime() -> CaptureRuntime {
    CaptureRuntime::new(
        "table-input-test",
        CaptureLimits {
            retained_bytes: 32 * 1024 * 1024,
            accounted_high_water_bytes: 64 * 1024 * 1024,
            metadata_source_read_bytes: 32 * 1024 * 1024,
            witnessed_subjects: 100_000,
            provider_paths: 100_000,
            opaque_handles: 1024,
            deadline_millis: 60_000,
            max_blocking_tasks: 2,
            max_open_subjects: 2,
        },
    )
    .unwrap()
}
fn capture(
    fixture: &Arc<Fixture>,
    runtime: &CaptureRuntime,
    limits: TableInputLimits,
) -> TableInputCapture {
    TableInputCapture::from_access(fixture.clone(), runtime.clone(), limits).unwrap()
}
fn log() -> LocalSourceDirectory<'static> {
    LocalSourceDirectory::Descendant(Path::new("log"))
}

#[test]
fn captured_witness_is_input_bound_and_zero_io_even_after_source_change_or_release() {
    let fixture = Fixture::new();
    fixture.write("log/a", b"original");
    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    let id = input
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    let original = input.member_witness(id).unwrap();
    assert_eq!(original.length, 8);
    let mut other = capture(&fixture, &runtime(), TableInputLimits::default());
    let other_id = other
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    assert_eq!(
        input.member_witness(other_id).unwrap_err().code,
        "unknownTableMember"
    );
    let frozen = input.finish(&mut || Ok(())).unwrap();
    assert!(
        frozen.native_table_root_label().is_none(),
        "a synthetic path is no native grant label"
    );
    let opens = fixture.opens.load(Ordering::Relaxed);
    let lists = fixture.lists.load(Ordering::Relaxed);
    fixture.write("log/a", b"changed length");
    fixture.live.store(false, Ordering::Release);
    assert!(frozen.native_table_root_label().is_none());
    assert_eq!(frozen.member_witness(id).unwrap(), original);
    assert_eq!(
        frozen.member_witness(other_id).unwrap_err().code,
        "unknownTableMember"
    );
    assert_eq!(fixture.opens.load(Ordering::Relaxed), opens);
    assert_eq!(fixture.lists.load(Ordering::Relaxed), lists);
    assert_eq!(rt.progress().metadata_source_read_bytes, 0);
}

#[test]
fn observed_witness_does_not_admit_replacement_or_canceled_capture() {
    let fixture = Fixture::new();
    fixture.write("log/a", b"original");
    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    let id = input
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    let original = input.member_witness(id).unwrap();
    fixture.write("log/a", b"changed length");
    assert_eq!(input.member_witness(id).unwrap(), original);
    assert_eq!(
        input
            .capture_metadata(Path::new("log/a"), 100, &mut || Ok(()))
            .unwrap_err()
            .code,
        "sourceChanged"
    );
    assert_eq!(
        input.finish(&mut || Ok(())).err().unwrap().code,
        "sourceChanged"
    );
    assert_eq!(rt.progress().metadata_source_read_bytes, 0);
    assert_eq!(rt.progress().working_bytes, 0);
    assert_eq!(rt.progress().outstanding_reservations, 0);

    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    let id = input
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    let original = input.member_witness(id).unwrap();
    let expected = AdapterFailure::new("callerCanceled", "original-cancel");
    assert_eq!(
        input
            .capture_metadata(Path::new("log/a"), 100, &mut || Err(expected.clone()))
            .unwrap_err(),
        expected
    );
    assert_eq!(input.member_witness(id).unwrap(), original);
    assert_eq!(input.finish(&mut || Ok(())).err().unwrap(), expected);
    assert_eq!(rt.progress().metadata_source_read_bytes, 0);
    assert_eq!(rt.progress().working_bytes, 0);
    assert_eq!(rt.progress().outstanding_reservations, 0);
}

#[test]
fn immutable_metadata_whitelist_and_independent_retained_audit_seal() {
    let fixture = Fixture::new();
    fixture.write("log/0.json", b"{\"version\":0}");
    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    assert_eq!(
        input
            .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
            .unwrap()
            .entries
            .len(),
        1
    );
    let id = input
        .capture_metadata(Path::new("log/0.json"), 100, &mut || Ok(()))
        .unwrap();
    assert_eq!(
        input.metadata_bytes(id).unwrap().as_ref(),
        b"{\"version\":0}"
    );
    let frozen = input.finish(&mut || Ok(())).unwrap();
    assert_eq!(rt.progress().metadata_source_read_bytes, 13);
    assert_eq!(rt.progress().working_bytes, 0);
    assert_eq!(rt.progress().outstanding_reservations, 0);
    rt.seal(frozen.retained_audit()).unwrap();
    assert_eq!(frozen.member_path(id).unwrap(), Path::new("log/0.json"));
    assert_eq!(frozen.member_size(id).unwrap(), 13);
    let other = Fixture::new();
    other.write("x", b"other");
    let mut other_input = capture(&other, &runtime(), TableInputLimits::default());
    let other_id = other_input
        .observe_member(Path::new("x"), &mut || Ok(()))
        .unwrap();
    assert_eq!(
        frozen.member_size(other_id).unwrap_err().code,
        "unknownTableMember"
    );
}

#[test]
fn discovery_is_fenced_at_open_but_future_versions_do_not_move_published_recipe() {
    let fixture = Fixture::new();
    fixture.write("log/0.json", b"v0");
    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    input
        .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
        .unwrap();
    let id = input
        .capture_metadata(Path::new("log/0.json"), 2, &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    fixture.write("log/1.json", b"v1");
    fixture.write("log/0.checkpoint.parquet", b"later");
    frozen.verify(&runtime(), &mut || Ok(())).unwrap();
    assert_eq!(frozen.metadata_bytes(id).unwrap().as_ref(), b"v0");
    let mut pending = capture(&fixture, &runtime(), TableInputLimits::default());
    pending
        .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
        .unwrap();
    fixture.write("log/2.json", b"v2");
    assert_eq!(
        pending.finish(&mut || Ok(())).err().unwrap().code,
        "sourceChanged"
    );
}

#[test]
fn required_namespace_carries_real_absence_evidence() {
    let fixture = Fixture::new();
    fixture.write("log/0.json", b"v0");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    let listing = input
        .list(log(), ObservationVerification::Required, &mut || Ok(()))
        .unwrap();
    assert!(
        !listing
            .entries
            .iter()
            .any(|entry| entry.name == "needed-if-present.json")
    );
    let frozen = input.finish(&mut || Ok(())).unwrap();
    fixture.write("log/needed-if-present.json", b"new");
    assert_eq!(
        frozen.verify(&runtime(), &mut || Ok(())).unwrap_err().code,
        "sourceChanged"
    );
}

#[test]
fn changed_member_refuses_live_reads_but_retained_artifact_remains_original() {
    let fixture = Fixture::new();
    fixture.write("log/0.json", b"v0");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    let id = input
        .capture_metadata(Path::new("log/0.json"), 2, &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    fixture.write("log/0.json", b"v9 changed");
    assert_eq!(
        frozen.verify(&runtime(), &mut || Ok(())).unwrap_err().code,
        "sourceChanged"
    );
    assert_eq!(
        frozen
            .read_member(id, 0..2, &runtime(), &mut || Ok(()))
            .unwrap_err()
            .code,
        "sourceChanged"
    );
    assert_eq!(frozen.metadata_bytes(id).unwrap().as_ref(), b"v0");
}

#[test]
fn replacement_path_never_rebinds_a_frozen_member_to_replacement_bytes() {
    let fixture = Fixture::new();
    fixture.write("log/0.json", b"v0");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    let id = input
        .observe_member(Path::new("log/0.json"), &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    fixture.write("replacement", b"v9");
    fs::rename(
        fixture.root.join("replacement"),
        fixture.root.join("log/0.json"),
    )
    .unwrap();
    match frozen.read_member(id, 0..2, &runtime(), &mut || Ok(())) {
        Ok(bytes) => assert_eq!(bytes.as_ref(), b"v0"),
        Err(error) => assert_eq!(error.code, "sourceChanged"),
    }
}

#[test]
fn per_file_total_and_repeat_capture_ceiling_errors_poison_the_attempt() {
    for total in [3, 4] {
        let fixture = Fixture::new();
        fixture.write("a", b"aa");
        fixture.write("b", b"bb");
        let limits = TableInputLimits {
            max_metadata_file_bytes: 2,
            max_metadata_bytes: total,
            ..TableInputLimits::default()
        };
        let mut input = capture(&fixture, &runtime(), limits);
        input
            .capture_metadata(Path::new("a"), 2, &mut || Ok(()))
            .unwrap();
        let result = input.capture_metadata(Path::new("b"), 2, &mut || Ok(()));
        assert_eq!(result.is_ok(), total == 4);
        if total == 3 {
            assert_eq!(
                input.finish(&mut || Ok(())).err().unwrap().code,
                "tableInputMetadataLimit"
            );
        }
    }
    let fixture = Fixture::new();
    fixture.write("a", b"aa");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    input
        .capture_metadata(Path::new("a"), 2, &mut || Ok(()))
        .unwrap();
    assert_eq!(
        input
            .capture_metadata(Path::new("a"), 1, &mut || Ok(()))
            .unwrap_err()
            .code,
        "tableInputMetadataLimit"
    );
    assert_eq!(
        input.finish(&mut || Ok(())).err().unwrap().code,
        "tableInputMetadataLimit"
    );
}

#[test]
fn listings_entries_descriptors_members_paths_and_ranges_have_exact_limits() {
    let fixture = Fixture::new();
    fixture.write("log/a", b"ab");
    let mut input = capture(
        &fixture,
        &runtime(),
        TableInputLimits {
            max_listings: 1,
            max_raw_entries: 3,
            ..TableInputLimits::default()
        },
    );
    assert_eq!(
        input
            .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
            .unwrap()
            .raw_entries,
        3
    );
    assert_eq!(
        input
            .list(
                LocalSourceDirectory::Root,
                ObservationVerification::Discovery,
                &mut || Ok(())
            )
            .unwrap_err()
            .code,
        "tableInputListingLimit"
    );
    let mut fewer = capture(
        &fixture,
        &runtime(),
        TableInputLimits {
            max_raw_entries: 2,
            ..TableInputLimits::default()
        },
    );
    assert_eq!(
        fewer
            .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
            .unwrap_err()
            .code,
        "sourceTreeEntryLimit"
    );
    let prior = fixture.opens.load(Ordering::Relaxed);
    let mut none = capture(
        &fixture,
        &runtime(),
        TableInputLimits {
            max_descriptors: 1,
            ..TableInputLimits::default()
        },
    );
    assert_eq!(
        none.observe_member(Path::new("log/a"), &mut || Ok(()))
            .unwrap_err()
            .code,
        "tableInputDescriptorLimit"
    );
    assert_eq!(fixture.opens.load(Ordering::Relaxed), prior);
    let path_bytes = fixture.root.join("log/a").as_os_str().len() + "log/a".len();
    let limits = TableInputLimits {
        max_members: 1,
        max_path_bytes: path_bytes,
        max_read_bytes: 1,
        ..TableInputLimits::default()
    };
    let mut input = capture(&fixture, &runtime(), limits);
    let id = input
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    assert!(
        frozen
            .read_member(id, 0..1, &runtime(), &mut || Ok(()))
            .is_ok()
    );
    assert_eq!(
        frozen
            .read_member(id, 0..2, &runtime(), &mut || Ok(()))
            .unwrap_err()
            .code,
        "invalidReadRange"
    );
    let mut smaller = capture(
        &fixture,
        &runtime(),
        TableInputLimits {
            max_path_bytes: path_bytes - 1,
            ..limits
        },
    );
    assert_eq!(
        smaller
            .observe_member(Path::new("log/a"), &mut || Ok(()))
            .unwrap_err()
            .code,
        "tableInputPathLimit"
    );
    fixture.write("other", b"x");
    let mut members = capture(&fixture, &runtime(), limits);
    members
        .observe_member(Path::new("log/a"), &mut || Ok(()))
        .unwrap();
    assert_eq!(
        members
            .observe_member(Path::new("other"), &mut || Ok(()))
            .unwrap_err()
            .code,
        "tableInputMemberLimit"
    );
}

#[test]
fn deep_member_walk_reserves_the_two_descriptor_peak_exactly() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.root.join("year/month")).unwrap();
    fixture.write("year/month/a", b"held");
    for ceiling in [2, 3] {
        let mut capture_limits = runtime().limits().clone();
        capture_limits.opaque_handles = ceiling as u64;
        let rt = CaptureRuntime::new("descriptor-peak", capture_limits).unwrap();
        let limits = TableInputLimits {
            max_descriptors: ceiling,
            ..TableInputLimits::default()
        };
        let mut input = capture(&fixture, &rt, limits);
        let before = fixture.opens.load(Ordering::Relaxed);
        let result = input.observe_member(Path::new("year/month/a"), &mut || Ok(()));
        if ceiling == 2 {
            assert_eq!(result.unwrap_err().code, "tableInputDescriptorLimit");
            assert_eq!(fixture.opens.load(Ordering::Relaxed), before);
        } else {
            let id = result.unwrap();
            assert_eq!(rt.progress().opaque_handles, 2);
            let frozen = input.finish(&mut || Ok(())).unwrap();
            // Descriptor verification and reads share the held File, no reopen.
            frozen.verify(&runtime(), &mut || Ok(())).unwrap();
            assert_eq!(
                frozen
                    .read_member(id, 0..4, &runtime(), &mut || Ok(()))
                    .unwrap()
                    .as_ref(),
                b"held"
            );
            assert_eq!(fixture.opens.load(Ordering::Relaxed), before + 1);
        }
    }
}

#[test]
fn quantum_accounting_settles_actual_bytes_and_preserves_original_interruption() {
    let fixture = Fixture::new();
    fixture.write("a", &vec![42; TABLE_READ_QUANTUM * 2 + 1]);
    for code in ["callerDeadline", "callerCanceled"] {
        let rt = runtime();
        let mut input = capture(&fixture, &rt, TableInputLimits::default());
        let expected = AdapterFailure::new(code, "original-subject");
        let result = input.capture_metadata(Path::new("a"), 200_000, &mut || {
            if rt.progress().metadata_source_read_bytes >= TABLE_READ_QUANTUM as u64 {
                Err(expected.clone())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), expected);
        assert_eq!(
            rt.progress().metadata_source_read_bytes,
            TABLE_READ_QUANTUM as u64
        );
        assert_eq!(rt.progress().working_bytes, 0);
        assert_eq!(rt.progress().outstanding_reservations, 0);
        assert_eq!(input.finish(&mut || Ok(())).err().unwrap(), expected);
    }
}

#[test]
fn returned_byte_clones_keep_working_admission_until_the_last_owner_drops() {
    let fixture = Fixture::new();
    fixture.write("a", b"abc");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    let id = input
        .observe_member(Path::new("a"), &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    let rt = runtime();
    let bytes = frozen.read_member(id, 0..3, &rt, &mut || Ok(())).unwrap();
    let clone = bytes.clone();
    drop(bytes);
    assert!(rt.progress().working_bytes >= 3);
    assert_eq!(rt.progress().metadata_source_read_bytes, 3);
    drop(clone);
    assert_eq!(rt.progress().working_bytes, 0);
    assert_eq!(rt.progress().outstanding_reservations, 0);
}

#[test]
fn grant_release_and_runtime_cancel_stop_new_reads_with_no_old_job_context() {
    let fixture = Fixture::new();
    fixture.write("a", b"abc");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    let id = input
        .capture_metadata(Path::new("a"), 3, &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    let fresh = runtime();
    fresh.request_cancel();
    assert_eq!(
        frozen
            .read_member(id, 0..1, &fresh, &mut || Ok(()))
            .unwrap_err(),
        AdapterFailure::canceled()
    );
    fixture.live.store(false, Ordering::Release);
    assert_eq!(
        frozen.verify(&runtime(), &mut || Ok(())).unwrap_err().code,
        "sourceReleased"
    );
    assert_eq!(
        frozen
            .read_member(id, 0..1, &runtime(), &mut || Ok(()))
            .unwrap_err()
            .code,
        "sourceReleased"
    );
    assert_eq!(frozen.metadata_bytes(id).unwrap().as_ref(), b"abc");
}

#[test]
fn discovery_hint_updates_do_not_invalidate_required_recipe_or_rebind_its_bytes() {
    let fixture = Fixture::new();
    fixture.write("log/hint", b"v0");
    fixture.write("log/0.json", b"selected");
    let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
    input
        .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
        .unwrap();
    let hint = input
        .capture_discovery_metadata(Path::new("log/hint"), 100, &mut || Ok(()))
        .unwrap();
    input
        .capture_metadata(Path::new("log/0.json"), 100, &mut || Ok(()))
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    fixture.write("log/hint", b"v1 later");
    frozen.verify(&runtime(), &mut || Ok(())).unwrap();
    assert_eq!(frozen.metadata_bytes(hint).unwrap().as_ref(), b"v0");
    assert_eq!(
        frozen
            .read_member(hint, 0..2, &runtime(), &mut || Ok(()))
            .unwrap_err()
            .code,
        "sourceChanged"
    );
    fixture.write("log/0.json", b"selected changed");
    assert_eq!(
        frozen.verify(&runtime(), &mut || Ok(())).unwrap_err().code,
        "sourceChanged"
    );
    let mut pending = capture(&fixture, &runtime(), TableInputLimits::default());
    pending
        .capture_discovery_metadata(Path::new("log/hint"), 100, &mut || Ok(()))
        .unwrap();
    fixture.write("log/hint", b"v2 drifted during Open");
    assert_eq!(
        pending.finish(&mut || Ok(())).err().unwrap().code,
        "sourceChanged"
    );
}

#[test]
fn required_member_role_only_upgrades_and_never_downgrades_on_path_reuse() {
    for required_first in [false, true] {
        let fixture = Fixture::new();
        fixture.write("log/hint", b"v0");
        let mut input = capture(&fixture, &runtime(), TableInputLimits::default());
        if required_first {
            input
                .capture_metadata(Path::new("log/hint"), 100, &mut || Ok(()))
                .unwrap();
            input
                .capture_discovery_metadata(Path::new("log/hint"), 100, &mut || Ok(()))
                .unwrap();
        } else {
            input
                .capture_discovery_metadata(Path::new("log/hint"), 100, &mut || Ok(()))
                .unwrap();
            input
                .observe_member(Path::new("log/hint"), &mut || Ok(()))
                .unwrap();
        }
        let frozen = input.finish(&mut || Ok(())).unwrap();
        fixture.write("log/hint", b"required changed");
        assert_eq!(
            frozen.verify(&runtime(), &mut || Ok(())).unwrap_err().code,
            "sourceChanged"
        );
    }
}

#[test]
fn final_listing_audit_remeasures_capacity_instead_of_trusting_cached_account() {
    let fixture = Fixture::new();
    fixture.write("log/a", b"a");
    let rt = runtime();
    let mut input = capture(&fixture, &rt, TableInputLimits::default());
    input
        .list(log(), ObservationVerification::Discovery, &mut || Ok(()))
        .unwrap();
    let actual = input.input.retained_audit();
    input.input.namespaces[0].listing.retained_bytes += 1234;
    assert_eq!(input.input.retained_audit(), actual);
    let frozen = input.finish(&mut || Ok(())).unwrap();
    assert_eq!(frozen.retained_audit(), actual);
    rt.seal(actual).unwrap();
}

#[test]
fn listing_and_later_verification_reserve_separate_scratch_before_native_work() {
    let fixture = Fixture::new();
    fs::remove_dir(fixture.root.join("log")).unwrap();
    let limits = TableInputLimits {
        max_members: 1,
        max_listings: 1,
        directory: LocalSourceTreeLimits {
            retained_bytes: 1,
            ..LocalSourceTreeLimits::default()
        },
        ..TableInputLimits::default()
    };
    let probe_rt = runtime();
    let probe = capture(&fixture, &probe_rt, limits);
    let base = probe.input.retained_audit().retained_bytes;
    let mut common = runtime().limits().clone();
    common.retained_bytes = base;
    common.accounted_high_water_bytes = base + 1;
    let narrow = CaptureRuntime::new("narrow-list", common).unwrap();
    let mut input = capture(&fixture, &narrow, limits);
    let before = fixture.lists.load(Ordering::Relaxed);
    assert_eq!(
        input
            .list(
                LocalSourceDirectory::Root,
                ObservationVerification::Required,
                &mut || Ok(())
            )
            .unwrap_err()
            .code,
        "tableInputCaptureLimit"
    );
    assert_eq!(fixture.lists.load(Ordering::Relaxed), before);
    let mut input = capture(&fixture, &runtime(), limits);
    input
        .list(
            LocalSourceDirectory::Root,
            ObservationVerification::Required,
            &mut || Ok(()),
        )
        .unwrap();
    let frozen = input.finish(&mut || Ok(())).unwrap();
    for allowance in [
        LOCAL_TABLE_LISTING_SCRATCH_BYTES,
        LOCAL_TABLE_LISTING_SCRATCH_BYTES + 1,
    ] {
        let mut common = runtime().limits().clone();
        common.retained_bytes = 1;
        common.accounted_high_water_bytes = allowance as u64;
        let rt = CaptureRuntime::new("verify-scratch", common).unwrap();
        let before = fixture.lists.load(Ordering::Relaxed);
        let result = frozen.verify(&rt, &mut || Ok(()));
        assert_eq!(
            result.is_ok(),
            allowance == LOCAL_TABLE_LISTING_SCRATCH_BYTES + 1
        );
        if result.is_err() {
            assert_eq!(fixture.lists.load(Ordering::Relaxed), before);
        }
        assert_eq!(rt.progress().working_bytes, 0);
    }
}
