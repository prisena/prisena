//! Copy store, copy file, quota and file-backed sink tests (WP12a; ADR-0242
//! items 6 and 7; B-R7, B-R8, B-R21 and the kernel part of B-R9).

use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::workspace_browser::contract::{
    BrowserPolicy, LiveResources, OperationId, PolicyEpoch, StopReason,
};
use crate::workspace_browser::policy::Policy;

use super::sink::WriteJobs;
use super::store::FileStage;
use super::tests_support::*;
use super::*;

fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| u8::try_from((index * 31 + 7) % 251).unwrap_or(0))
        .collect()
}

/// A canonical, private temporary parent (macOS temporary paths go through
/// links; the store refuses a parent open to group or other).
fn temp_parent() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("temporary directory");
    let path = directory.path().canonicalize().expect("canonical path");
    (directory, path)
}

fn store_path(parent: &Path) -> PathBuf {
    parent.join(STORE_DIRECTORY_NAME)
}

fn entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("listing")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn storage_failure(failure: CaptureFailure) -> bool {
    failure.code() == CaptureFailureCode::StorageUnavailable
}

fn refused_at(failure: CaptureFailure, step: &'static str) -> bool {
    storage_failure(failure) && failure.detail() == CaptureDetail::Transport { step, code: None }
}

fn effective_owner() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Waits until no copy write job of `jobs` runs any more.
async fn jobs_idle(jobs: &WriteJobs) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while jobs.live() != LiveResources::default() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("write job exited");
}

// --- The store directory ---

#[test]
fn native_metadata_is_exact_read_only_unlinked_and_refuses_partial_publication() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let bytes = pattern(2 * 64 * 1024 + 7);
    let file = store
        .seal_metadata_segments(&[&bytes[..40], &bytes[40..]], || Ok(()))
        .unwrap();
    let metadata = file.metadata().unwrap();
    assert!(metadata.is_file());
    assert_eq!(metadata.len(), bytes.len() as u64);
    assert_eq!(metadata.nlink(), 0);
    let mut actual = vec![0; bytes.len()];
    file.read_exact_at(&mut actual, 0).unwrap();
    assert_eq!(actual, bytes);
    assert!(file.write_all_at(b"mutation", 0).is_err());
    assert!(entries(&store_path(&parent)).is_empty());
    drop(file);
    // Refuse before creation, each write, seal, and final publication. Every
    // partial path closes its real descriptors and exposes no named bytes.
    for refuse_at in 0..6 {
        let mut ordinal = 0;
        assert!(
            store
                .seal_metadata_segments(&[&bytes[..40], &bytes[40..]], || {
                    let current = ordinal;
                    ordinal += 1;
                    if current == refuse_at {
                        Err(CaptureFailure::stopped(StopReason::Cancelled))
                    } else {
                        Ok(())
                    }
                })
                .is_err()
        );
        assert!(entries(&store_path(&parent)).is_empty());
    }
    let mut called = false;
    assert!(
        store
            .seal_metadata_segments(&[], || {
                called = true;
                Ok(())
            })
            .is_err()
    );
    assert!(!called, "invalid extent refuses before any filesystem work");
    let largest = vec![0; prisena_format_plugin_contract::hdfs_source_metadata::MAX_METADATA_BYTES];
    assert!(
        store
            .seal_metadata_segments(&[b"header", &largest], || {
                called = true;
                Ok(())
            })
            .is_err()
    );
    assert!(
        !called,
        "the header does not increase the whole-input ceiling"
    );
    assert!(entries(&store_path(&parent)).is_empty());
}

#[test]
fn the_store_is_a_private_directory_of_this_user_reached_without_links() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    assert_eq!(store.leftovers_removed(), 0);
    let metadata = fs::symlink_metadata(store_path(&parent)).unwrap();
    assert!(metadata.is_dir());
    assert_eq!(metadata.mode() & 0o777, 0o700);
    assert!(store.available_bytes().unwrap() > 0);

    // Reopening reuses the same directory; a widened mode is closed again.
    fs::set_permissions(store_path(&parent), fs::Permissions::from_mode(0o755)).unwrap();
    let again = CaptureStore::open(&parent).unwrap();
    drop(again);
    let reopened = fs::symlink_metadata(store_path(&parent)).unwrap();
    assert_eq!(reopened.ino(), metadata.ino());
    assert_eq!(reopened.mode() & 0o777, 0o700);
    assert_eq!(reopened.uid(), effective_owner());
}

#[test]
fn a_shared_or_foreign_parent_is_refused_before_anything_is_created() {
    // This user's directory, but open to group and other.
    let (_guard, parent) = temp_parent();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(refused_at(
        CaptureStore::open(&parent).unwrap_err(),
        "store.parentShared"
    ));
    assert!(!store_path(&parent).exists());
    // A shared temporary directory owned by root (`TMPDIR=/tmp`).
    assert!(refused_at(
        CaptureStore::open(Path::new("/private/tmp")).unwrap_err(),
        "store.parentShared"
    ));
}

/// The review's attack: another user creates the store directory first and
/// grants this user `writesecurity` (and the rest) through an ACL, so that
/// `fchmod` would succeed. The owner check refuses it before anything
/// changes or opens it. Single-user tests model the other owner through the
/// owner argument.
#[test]
fn a_store_directory_another_user_created_is_refused_whatever_its_acl() {
    let (_guard, parent) = temp_parent();
    let directory = store_path(&parent);
    fs::create_dir(&directory).unwrap();
    let granted = Command::new("/bin/chmod")
        .arg("+a")
        .arg(
            "everyone allow list,search,add_file,delete_child,writesecurity,\
             file_inherit,directory_inherit",
        )
        .arg(&directory)
        .status()
        .unwrap();
    assert!(granted.success());
    let mode = fs::symlink_metadata(&directory).unwrap().mode();
    let parent_directory = fs::File::open(&parent).unwrap();
    let other = effective_owner().wrapping_add(1);
    assert!(refused_at(
        store::store_directory(&parent_directory, other).unwrap_err(),
        "store.owner"
    ));
    // Refused before any change: the mode is untouched and nothing is in it.
    assert_eq!(fs::symlink_metadata(&directory).unwrap().mode(), mode);
    assert!(entries(&directory).is_empty());
}

#[test]
fn a_store_directory_without_its_owner_bits_is_repaired() {
    // What a restrictive umask leaves: a directory this user cannot open.
    let (_guard, parent) = temp_parent();
    fs::create_dir(store_path(&parent)).unwrap();
    fs::set_permissions(store_path(&parent), fs::Permissions::from_mode(0o000)).unwrap();
    let store = CaptureStore::open(&parent).unwrap();
    assert_eq!(
        fs::symlink_metadata(store_path(&parent)).unwrap().mode() & 0o777,
        0o700
    );
    drop(store.create_file().unwrap());
}

#[test]
fn the_default_parent_is_the_canonical_per_user_temporary_directory() {
    let parent = CaptureStore::default_parent().unwrap();
    assert!(parent.is_absolute());
    assert!(parent.is_dir());
    assert_eq!(parent, parent.canonicalize().unwrap());
}

#[test]
fn a_store_name_that_is_a_link_or_a_file_is_refused() {
    let (_guard, parent) = temp_parent();
    let elsewhere = parent.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, store_path(&parent)).unwrap();
    assert!(storage_failure(CaptureStore::open(&parent).unwrap_err()));
    assert!(entries(&elsewhere).is_empty());

    let (_guard, parent) = temp_parent();
    fs::write(store_path(&parent), b"not a directory").unwrap();
    assert!(storage_failure(CaptureStore::open(&parent).unwrap_err()));

    // A parent reached through a link is refused too.
    let (_guard, real) = temp_parent();
    let link = real.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(storage_failure(CaptureStore::open(&link).unwrap_err()));
}

#[test]
fn opening_the_store_removes_only_leftover_copy_names() {
    let (_guard, parent) = temp_parent();
    let directory = store_path(&parent);
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    let outside = parent.join("outside.txt");
    fs::write(&outside, b"keep me").unwrap();
    fs::write(directory.join("copy-0123"), b"").unwrap();
    std::os::unix::fs::symlink(&outside, directory.join("copy-link")).unwrap();
    fs::create_dir(directory.join("copy-directory")).unwrap();
    fs::write(directory.join("notes.txt"), b"not ours").unwrap();

    let store = CaptureStore::open(&parent).unwrap();
    assert_eq!(store.leftovers_removed(), 2);
    assert_eq!(store.leftovers_skipped(), 0);
    assert_eq!(entries(&directory), vec!["copy-directory", "notes.txt"]);
    // The link was removed, never followed.
    assert_eq!(fs::read(&outside).unwrap(), b"keep me");
}

/// Clears the user-immutable flag of a test leftover, so its directory can
/// be removed whatever the test's outcome.
struct Immutable(PathBuf);

impl Immutable {
    fn set(path: PathBuf) -> Self {
        let flagged = Command::new("/usr/bin/chflags")
            .arg("uchg")
            .arg(&path)
            .status()
            .unwrap();
        assert!(flagged.success());
        Self(path)
    }
}

impl Drop for Immutable {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/chflags")
            .arg("nouchg")
            .arg(&self.0)
            .status();
    }
}

#[test]
fn a_leftover_that_cannot_be_removed_is_skipped_and_counted() {
    let (_guard, parent) = temp_parent();
    let directory = store_path(&parent);
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(directory.join("copy-stuck"), b"").unwrap();
    fs::write(directory.join("copy-gone"), b"").unwrap();
    let _flag = Immutable::set(directory.join("copy-stuck"));
    // The unlink fails with EPERM; the store still opens and works.
    let store = CaptureStore::open(&parent).unwrap();
    assert_eq!(store.leftovers_removed(), 1);
    assert_eq!(store.leftovers_skipped(), 1);
    assert_eq!(entries(&directory), vec!["copy-stuck"]);
    drop(store.create_file().unwrap());
}

#[test]
fn only_an_open_with_no_other_store_open_removes_leftovers() {
    let (_guard, parent) = temp_parent();
    let first = CaptureStore::open(&parent).unwrap();
    // Another live store's provisional name, which a second open (another
    // process or build of this user) must not remove.
    fs::write(store_path(&parent).join("copy-live"), b"").unwrap();
    let second = CaptureStore::open(&parent).unwrap();
    assert_eq!(second.leftovers_removed(), 0);
    assert_eq!(entries(&store_path(&parent)), vec!["copy-live"]);
    drop(first);
    drop(second);
    let third = CaptureStore::open(&parent).unwrap();
    assert_eq!(third.leftovers_removed(), 1);
    assert!(entries(&store_path(&parent)).is_empty());
}

// --- Copy files ---

#[test]
fn a_copy_file_has_no_name_before_any_byte() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let file = store.create_file().unwrap();
    assert!(entries(&store_path(&parent)).is_empty());
    let writer = file.writer();
    let metadata = writer.metadata().unwrap();
    assert_eq!(metadata.nlink(), 0);
    assert_eq!(metadata.mode() & 0o077, 0);

    let content = pattern(100_000);
    store::write_all_at(&writer, 0, &content[..60_000], 4096).unwrap();
    store::write_all_at(&writer, 60_000, &content[60_000..], 4096).unwrap();
    drop(writer);
    let sealed = file.seal(content.len() as u64).unwrap();
    assert_eq!(sealed.length(), 100_000);
    assert_eq!(sealed.read_all().unwrap(), content);

    // The delivered descriptor is the same file, read-only and nameless.
    let delivered = fs::File::from(sealed.into_descriptor());
    let delivered_metadata = delivered.metadata().unwrap();
    assert_eq!(
        (delivered_metadata.dev(), delivered_metadata.ino()),
        (metadata.dev(), metadata.ino())
    );
    assert_eq!(delivered_metadata.nlink(), 0);
    assert!(delivered.write_at(b"x", 0).is_err());
    assert!(entries(&store_path(&parent)).is_empty());
}

#[test]
fn sealing_checks_the_copy_and_its_writers() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let file = store.create_file().unwrap();
    store::write_all_at(&file.writer(), 0, &[1; 10], 4).unwrap();
    assert!(storage_failure(file.seal(11).unwrap_err()));

    // A writable descriptor still in use is never sealed.
    let file = store.create_file().unwrap();
    let writer = file.writer();
    assert!(storage_failure(file.seal(0).unwrap_err()));
    drop(writer);
}

#[test]
fn a_failed_creation_removes_the_name_it_made() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    // `Opened` takes the path of a failed `fstat` on the new descriptor.
    for failing in [FileStage::Opened, FileStage::Created] {
        let refused = store
            .create_file_with(|stage| {
                if stage == failing {
                    Err(io::Error::other("injected"))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(storage_failure(refused), "{failing:?}");
        assert!(entries(&store_path(&parent)).is_empty(), "{failing:?}");
    }
}

#[test]
fn a_copy_name_swapped_for_a_fifo_never_blocks_the_twin_open() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let directory = store_path(&parent);
    let fifo = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&fifo);
    let swapped = directory.clone();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let created = store.create_file_with(|stage| {
            if stage == FileStage::Created {
                // A same-user swap: the name now refers to a FIFO.
                let name = entries(&swapped).pop().expect("the new name");
                let path = swapped.join(name);
                fs::remove_file(&path)?;
                let made = Command::new("/usr/bin/mkfifo").arg(&path).status()?;
                assert!(made.success());
                *seen.lock().unwrap() = Some(path);
            }
            Ok(())
        });
        let _ = done.send(created.err());
    });
    let refused = match finished.recv_timeout(Duration::from_secs(10)) {
        Ok(refused) => refused,
        Err(_) => {
            // Unblock a reader stuck in open(2) before failing.
            if let Some(path) = fifo.lock().unwrap().as_ref() {
                let _ = fs::OpenOptions::new().write(true).open(path);
            }
            panic!("the twin open blocked on a FIFO");
        }
    };
    assert!(refused_at(refused.expect("refused"), "copy.twin"));
    // The FIFO is not this capture's file, so its name is left alone.
    assert_eq!(entries(&directory).len(), 1);
}

// --- Crashes, modelled by a child process that ends without cleanup ---

const CRASH_ENV: &str = "PRISENA_CAPTURE_CRASH_TEST";
const CRASH_EXIT: i32 = 9;

/// Runs only in a child started by the crash tests: it ends the process with
/// no destructor, as a crash would, at the requested stage.
#[test]
fn crash_child() {
    let Ok(spec) = std::env::var(CRASH_ENV) else {
        return;
    };
    let (stage, parent) = spec.split_once(':').expect("stage:parent");
    let store = CaptureStore::open(Path::new(parent)).expect("store");
    match stage {
        "created" => {
            let _ = store.create_file_with(|stage| {
                if stage == FileStage::Created {
                    std::process::exit(CRASH_EXIT);
                }
                Ok(())
            });
        }
        "written" => {
            let file = store.create_file().expect("file");
            store::write_all_at(&file.writer(), 0, &pattern(64 * 1024), 4096).expect("write");
            std::process::exit(CRASH_EXIT);
        }
        _ => {}
    }
    std::process::exit(1);
}

fn crash_at(stage: &str, parent: &Path) {
    let status = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            "captured_copy::storage_tests::crash_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CRASH_ENV, format!("{stage}:{}", parent.display()))
        .status()
        .expect("child process");
    assert_eq!(status.code(), Some(CRASH_EXIT), "{stage}");
}

#[test]
fn a_crash_while_writing_leaves_no_name() {
    let (_guard, parent) = temp_parent();
    crash_at("written", &parent);
    assert!(entries(&store_path(&parent)).is_empty());
}

#[test]
fn a_crash_before_the_unlink_leaves_an_empty_name_that_startup_removes() {
    let (_guard, parent) = temp_parent();
    crash_at("created", &parent);
    let left = entries(&store_path(&parent));
    assert_eq!(left.len(), 1);
    assert!(left[0].starts_with("copy-"));
    assert_eq!(
        fs::metadata(store_path(&parent).join(&left[0]))
            .unwrap()
            .len(),
        0
    );
    let store = CaptureStore::open(&parent).unwrap();
    assert_eq!(store.leftovers_removed(), 1);
    assert!(entries(&store_path(&parent)).is_empty());
}

// --- Quota (B-R8, B-R21) ---

fn quota_limits() -> QuotaLimits {
    QuotaLimits {
        process_bytes: 1_000,
        process_captures: 2,
        binding_captures: 1,
        free_space_floor: 100,
    }
}

fn request_on(binding: &str, id: u64) -> CaptureRequest {
    let mut revision = test_binding(CaptureProtocol::Sftp);
    revision.binding = binding.to_owned();
    CaptureRequest::new(
        OperationId(id),
        CaptureProtocol::Sftp,
        revision,
        "mount-1".to_owned(),
        CaptureTarget::new(b"/data", b"a.parquet").unwrap(),
        None,
        test_limits(),
    )
    .unwrap()
}

#[test]
fn slots_bound_process_and_binding_concurrency() {
    let quota = CaptureQuota::new(quota_limits());
    assert_eq!(quota.limits(), quota_limits());
    let first = quota.begin(&request_on("binding-a", 1)).unwrap();
    assert!(first.admits(&quota, &request_on("binding-a", 2)));
    assert!(!first.admits(&quota, &request_on("binding-b", 2)));
    assert!(!first.admits(
        &CaptureQuota::new(quota_limits()),
        &request_on("binding-a", 2)
    ));
    let busy = quota.begin(&request_on("binding-a", 2)).unwrap_err();
    assert_eq!(busy.code(), CaptureFailureCode::Busy);
    let second = quota.begin(&request_on("binding-b", 3)).unwrap();
    assert_eq!(
        quota.begin(&request_on("binding-c", 4)).unwrap_err().code(),
        CaptureFailureCode::Busy
    );
    assert_eq!(quota.usage().captures, 2);
    drop(first);
    assert!(quota.begin(&request_on("binding-a", 5)).is_ok());
    drop(second);
}

#[test]
fn reservations_keep_the_quota_and_the_free_space_floor() {
    let quota = CaptureQuota::new(quota_limits());
    let first = quota.reserve(600, 10_000).unwrap();
    assert_eq!(first.bytes(), 600);
    assert_eq!(
        quota.reserve(500, 10_000).unwrap_err().code(),
        CaptureFailureCode::Quota
    );
    // The floor, this reservation and the unsealed 600 must all fit.
    assert_eq!(
        quota.reserve(300, 999).unwrap_err().code(),
        CaptureFailureCode::DiskSpace
    );
    let second = quota.reserve(300, 1_000).unwrap();
    assert_eq!(
        quota.usage(),
        QuotaUsage {
            captures: 0,
            live_bytes: 900,
            unsealed_bytes: 900,
        }
    );
    drop(first);
    drop(second);
    assert_eq!(quota.usage(), QuotaUsage::default());
}

#[test]
fn a_sealed_lease_shrinks_and_stays_charged_until_it_is_dropped() {
    let quota = CaptureQuota::new(quota_limits());
    let mut lease = quota.reserve(1_000, 10_000).unwrap();
    lease.seal(400);
    assert_eq!(lease.bytes(), 400);
    assert_eq!(
        quota.usage(),
        QuotaUsage {
            captures: 0,
            live_bytes: 400,
            unsealed_bytes: 0,
        }
    );
    // B-R21: charged until the Worker's release drops it, never earlier.
    lease.seal(400);
    assert_eq!(quota.usage().live_bytes, 400);
    drop(lease);
    assert_eq!(quota.usage(), QuotaUsage::default());
}

#[test]
fn the_repeated_connect_handshake_and_cleanup_values_are_the_browsers() {
    let browser = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let capture = CaptureLimits::from_policy();
    assert_eq!(capture.connect, browser.slice.connect);
    assert_eq!(
        capture.handshake_input_bytes,
        browser.slice.handshake_input_bytes
    );
    assert_eq!(capture.cleanup, browser.cleanup);
}

#[test]
fn the_policy_bounds_are_the_adopted_proposals() {
    let limits = QuotaLimits::from_policy();
    assert_eq!(limits.process_bytes, 2 * 1024 * 1024 * 1024);
    assert_eq!((limits.process_captures, limits.binding_captures), (2, 1));
    assert_eq!(limits.free_space_floor, 2 * 1024 * 1024 * 1024);
    let capture = CaptureLimits::from_policy();
    assert!(capture.validate().is_ok());
    assert_eq!(capture.max_bytes, 512 * 1024 * 1024);
    assert_eq!(capture.wall, Duration::from_secs(600));
    assert_eq!(capture.memory_bytes, 8 * 1024 * 1024);
    assert_eq!(capture.revalidation_bytes, 64 * 1024 * 1024);
    assert_eq!(capture.connect, Duration::from_secs(5));
    assert_eq!(capture.handshake_input_bytes, 1024 * 1024);
    // The SFTP window after measurement (64 × 32 KiB) fits the transport's
    // share of the paid memory.
    assert!(capture.transport_memory_bytes() >= 64 * 32 * 1024);
}

// --- The file-backed sink ---

fn observation(bytes: u64, basis: SizeBasis) -> CaptureObservation {
    CaptureObservation {
        kind: ObservedKind::RegularFile,
        size: Some(ObservedSize { bytes, basis }),
        modified: Some(crate::workspace_browser::wire::BrowserModifiedTime {
            unix_seconds: 1_793_000_000,
            nanoseconds: 0,
            precision: crate::workspace_browser::wire::BrowserTimePrecision::Seconds,
        }),
        unique: None,
    }
}

fn ftps_request(limits: CaptureLimits) -> CaptureRequest {
    test_request(CaptureProtocol::Ftps, b"a.parquet", limits, None)
}

async fn file_admission(
    store: &CaptureStore,
    quota: &CaptureQuota,
    limits: CaptureLimits,
) -> Result<CaptureAdmission, CaptureFailure> {
    CaptureAdmission::with_store(&ftps_request(limits), store.clone(), quota.clone(), None).await
}

#[tokio::test]
async fn a_file_backed_sink_hashes_in_order_and_delivers_a_read_only_copy() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let quota = CaptureQuota::new(QuotaLimits {
        process_bytes: 10 * 1024 * 1024,
        free_space_floor: 0,
        ..quota_limits()
    });
    let content = pattern(200_000);
    let mut sink = file_admission(&store, &quota, test_limits())
        .await
        .unwrap()
        .admit(&observation(200_000, SizeBasis::Exact))
        .unwrap();
    // Reserved before any byte; the copy has no name.
    assert_eq!(quota.usage().live_bytes, 200_000);
    assert!(entries(&store_path(&parent)).is_empty());
    for start in [100_000usize, 0, 150_000, 50_000] {
        sink.write_at(start as u64, &content[start..start + 50_000])
            .await
            .unwrap();
    }
    let content_sealed = sink.seal().await.unwrap();
    assert_eq!(content_sealed.length(), 200_000);
    assert_eq!(
        content_sealed.sha256(),
        <[u8; 32]>::from(Sha256::digest(&content))
    );
    assert_eq!(content_sealed.bytes(), content);
    let (descriptor, lease): (OwnedFd, QuotaLease) = content_sealed.into_delivery().unwrap();
    let delivered = fs::File::from(descriptor);
    assert!(delivered.write_at(b"x", 0).is_err());
    let mut first = [0u8; 16];
    delivered.read_exact_at(&mut first, 0).unwrap();
    assert_eq!(&first[..], &content[..16]);
    // B-R21: the quota stays charged until the Session's release drops it.
    assert_eq!(quota.usage().live_bytes, 200_000);
    drop(lease);
    assert_eq!(quota.usage().live_bytes, 0);
    assert!(entries(&store_path(&parent)).is_empty());
}

#[tokio::test]
async fn a_stream_end_reserves_the_cap_and_shrinks_to_its_length() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let limits = CaptureLimits {
        max_bytes: 4096,
        ..test_limits()
    };
    let quota = CaptureQuota::new(QuotaLimits {
        process_bytes: 10_000,
        free_space_floor: 0,
        ..quota_limits()
    });
    let mut sink = file_admission(&store, &quota, limits)
        .await
        .unwrap()
        .admit(&observation(1_000, SizeBasis::Approximate))
        .unwrap();
    assert_eq!(quota.usage().live_bytes, 4096);
    sink.append(&pattern(1_500)).await.unwrap();
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.basis(), LengthBasis::StreamEnd);
    assert_eq!(
        quota.usage(),
        QuotaUsage {
            captures: 0,
            live_bytes: 1_500,
            unsealed_bytes: 0,
        }
    );
    drop(sealed);
    assert_eq!(quota.usage(), QuotaUsage::default());
}

#[tokio::test]
async fn the_quota_and_the_free_space_floor_refuse_before_any_byte() {
    // B-R8, kernel part. A size past the quota: refused at admission.
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let small = CaptureQuota::new(QuotaLimits {
        process_bytes: 100,
        free_space_floor: 0,
        ..quota_limits()
    });
    let refused = file_admission(&store, &small, test_limits())
        .await
        .unwrap()
        .admit(&observation(200, SizeBasis::Exact))
        .unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Quota);

    // No room for one byte: refused while staging, before the transport
    // connects, and no copy file is made.
    let held = small.reserve(100, u64::MAX).unwrap();
    let refused = file_admission(&store, &small, test_limits())
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::Quota);
    drop(held);
    let floor = CaptureQuota::new(QuotaLimits {
        process_bytes: u64::MAX,
        free_space_floor: u64::MAX / 2,
        ..quota_limits()
    });
    let refused = file_admission(&store, &floor, test_limits())
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::DiskSpace);
    assert_eq!(small.usage(), QuotaUsage::default());
    assert_eq!(floor.usage(), QuotaUsage::default());
    assert!(entries(&store_path(&parent)).is_empty());
}

#[tokio::test]
async fn a_full_volume_while_writing_is_capture_disk_space() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let quota = CaptureQuota::new(QuotaLimits {
        process_bytes: 10_000,
        free_space_floor: 0,
        ..quota_limits()
    });
    for (kind, code) in [
        (io::ErrorKind::StorageFull, CaptureFailureCode::DiskSpace),
        (io::ErrorKind::QuotaExceeded, CaptureFailureCode::DiskSpace),
        (io::ErrorKind::Other, CaptureFailureCode::StorageUnavailable),
    ] {
        let mut sink = file_admission(&store, &quota, test_limits())
            .await
            .unwrap()
            .failing_writes(kind)
            .admit(&observation(100, SizeBasis::Exact))
            .unwrap();
        let refused = sink.write_at(0, &[1; 100]).await.unwrap_err();
        assert_eq!(refused.code(), code, "{kind:?}");
        assert_eq!(sink.failure(), Some(refused));
        drop(sink);
    }
    // Every failed copy returned its reservation.
    assert_eq!(quota.usage(), QuotaUsage::default());
}

fn open_quota_of(bytes: u64) -> CaptureQuota {
    CaptureQuota::new(QuotaLimits {
        process_bytes: bytes,
        free_space_floor: 0,
        ..quota_limits()
    })
}

/// The review's repro, now the contract: a write counts only once its future
/// completes with `Ok`. Dropping one earlier poisons the sink at once, and
/// later calls refuse without waiting for the write job still running.
#[tokio::test]
async fn a_write_dropped_before_it_completes_abandons_the_capture() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let quota = open_quota_of(10_000);
    let content = pattern(3_000);
    let (release, gate) = std::sync::mpsc::channel();
    let admission = file_admission(&store, &quota, test_limits())
        .await
        .unwrap()
        .held_writes(gate);
    let jobs = admission.write_jobs();
    let mut sink = admission
        .admit(&observation(3_000, SizeBasis::Exact))
        .unwrap();
    let dropped = tokio::time::timeout(
        Duration::from_millis(5),
        sink.write_at(0, &content[..1_000]),
    )
    .await;
    assert!(dropped.is_err());
    let abandoned = sink.failure().expect("poisoned at once");
    assert_eq!(abandoned.code(), CaptureFailureCode::Incomplete);
    assert_eq!(
        abandoned.detail(),
        CaptureDetail::Sink(SinkRefusal::Abandoned)
    );
    let next = tokio::time::timeout(
        Duration::from_secs(5),
        sink.write_at(1_000, &content[1_000..2_000]),
    )
    .await
    .expect("refused without waiting for the held job");
    assert_eq!(next, Err(abandoned));
    assert_eq!(
        sink.revalidate(&observation(3_000, SizeBasis::Exact)),
        Err(abandoned)
    );
    assert_eq!(sink.seal().await.err(), Some(abandoned));
    // The job still running keeps the copy's quota until it exits.
    assert_eq!(jobs.live().tasks, 1);
    assert_eq!(quota.usage().live_bytes, 3_000);
    drop(release);
    jobs_idle(&jobs).await;
    assert_eq!(quota.usage(), QuotaUsage::default());
}

#[tokio::test]
async fn a_stop_ends_the_wait_for_a_write_job_which_stays_paid() {
    let (_guard, parent) = temp_parent();
    let store = CaptureStore::open(&parent).unwrap();
    let quota = open_quota_of(10_000);
    let (release, gate) = std::sync::mpsc::channel();
    let control = CaptureControl::new(FakeStop::default());
    let mut admission = file_admission(&store, &quota, test_limits())
        .await
        .unwrap()
        .held_writes(gate);
    admission.attach_stop(control.signal());
    let jobs = admission.write_jobs();
    let mut sink = admission
        .admit(&observation(2_000, SizeBasis::Exact))
        .unwrap();
    let stopper = control.clone();
    let stop = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        stopper.request_stop(StopReason::Cancelled);
    });
    // Awaited, never dropped: the stop ends it while its job is held.
    let refused = tokio::time::timeout(Duration::from_secs(5), sink.write_at(0, &pattern(2_000)))
        .await
        .expect("the stop ended the write")
        .unwrap_err();
    stop.await.unwrap();
    assert_eq!(refused.code(), CaptureFailureCode::Canceled);
    assert_eq!(sink.failure(), Some(refused));
    assert_eq!(jobs.live().tasks, 1);
    drop(sink);
    assert_eq!(
        quota.usage().live_bytes,
        2_000,
        "the dropped sink's lease waits for its job"
    );
    drop(release);
    jobs_idle(&jobs).await;
    assert_eq!(quota.usage(), QuotaUsage::default());
}
