use std::fs::{self, File};
use std::future::{Future, pending, poll_fn};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use tokio::sync::Notify;

use super::budget::{RangeCapacity, RangeScheduler};
use super::loopback::LoopbackBackend;
use super::*;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_TIMEOUT, future)
        .await
        .expect("storage work stopped making progress")
}

async fn expect_pending<F: Future>(mut future: Pin<&mut F>) {
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

fn key(connection: &str, revision: &str) -> StorageSessionKey {
    StorageSessionKey {
        connection_id: connection.into(),
        connection_revision: revision.into(),
        credential_binding: "binding".into(),
        trust_epoch: 1,
    }
}

fn locator(path: impl Into<PathBuf>) -> RemoteLocator {
    RemoteLocator::relative(path.into()).unwrap()
}

fn scope(
    access: &StorageAccess,
    session: StorageSessionHandle,
    envelope: OperationEnvelope,
) -> RequestScope {
    RequestScope {
        session,
        operation: access.begin_operation(session, envelope, None).unwrap(),
    }
}

fn stat_request(scope: RequestScope) -> StatRequest {
    StatRequest {
        scope,
        locator: locator(""),
        kind: StatKind::Entry,
    }
}

#[tokio::test]
async fn vault_lock_drains_existing_sessions_and_denies_new_admission_until_unlock() {
    let directory = TempDir::new().unwrap();
    let access = StorageAccess::new().unwrap();
    let make_backend = || open_directory(directory.path());
    let connection = key("loopback", "1");
    let active = access.session(connection.clone(), make_backend).unwrap();
    let admitted = scope(&access, active, LIST_DIRECTORY_ENVELOPE);
    let drained = Arc::new(AtomicBool::new(false));
    access
        .session(key("idle", "1"), || {
            StatBackend::new(|_: IoContext| async { Ok(directory_stat()) })
                .track_drain(drained.clone())
        })
        .unwrap();
    let candidate = access
        .sessions
        .create_check(
            &access.handle,
            connection.clone(),
            make_backend(),
            access.idle_timeout,
        )
        .unwrap();

    access.set_vault_locked(true);
    assert!(drained.load(Ordering::Acquire));
    assert_eq!(
        access
            .session(connection.clone(), make_backend)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    assert_eq!(
        access
            .begin_operation(active, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable
    );
    assert_eq!(
        access
            .sessions
            .promote_check(candidate, crate::AuthenticationMethod::Simple, None),
        Err(StorageFailure::CredentialUnavailable)
    );
    assert_eq!(
        access
            .stat(stat_request(admitted))
            .await
            .unwrap()
            .value
            .kind,
        EntryKind::Directory
    );

    access.set_vault_locked(false);
    let fresh = access.session(connection, make_backend).unwrap();
    assert_ne!(fresh, active);
    let new_operation = access
        .begin_operation(fresh, LIST_DIRECTORY_ENVELOPE, None)
        .unwrap();
    access.finish_operation(admitted.operation);
    access.finish_operation(new_operation);
}

fn open_directory(path: &Path) -> LoopbackBackend {
    LoopbackBackend::new(File::open(path).unwrap())
}

async fn witness(access: &StorageAccess, scope: RequestScope, path: &str) -> BoundFile {
    let locator = locator(path);
    let reply = access
        .stat(StatRequest {
            scope,
            locator: locator.clone(),
            kind: StatKind::FileWitness,
        })
        .await
        .unwrap();
    assert_eq!(reply.usage.logical_requests, 1);
    assert_eq!(reply.usage.physical_attempts, 1);
    BoundFile {
        locator,
        witness: reply.value.witness.unwrap(),
    }
}

#[tokio::test]
async fn job_queue_refuses_after_the_sixteenth_waiter() {
    let scheduler = Arc::new(RangeScheduler::default());
    let operation = RangeCapacity::job();
    let mut active = Vec::new();
    for _ in 0..JOB_ACTIVE_RANGES {
        active.push(within(scheduler.take(&operation, 1)).await.unwrap());
    }
    let mut queued = Vec::new();
    for _ in 0..JOB_QUEUED_RANGES {
        let mut request = Box::pin(scheduler.take(&operation, 1));
        expect_pending(request.as_mut()).await;
        queued.push(request);
    }
    assert!(matches!(
        within(scheduler.take(&operation, 1)).await,
        Err(StorageFailure::Limit(LimitAxis::JobQueue))
    ));

    drop(queued.pop());
    let mut replacement = Box::pin(scheduler.take(&operation, 1));
    expect_pending(replacement.as_mut()).await;
    drop(active.pop());
    within(replacement).await.unwrap();
}

#[tokio::test]
async fn process_concurrency_and_queue_cover_all_jobs() {
    let scheduler = Arc::new(RangeScheduler::default());
    let active_jobs: [_; 4] = std::array::from_fn(|_| RangeCapacity::job());
    let mut active = Vec::new();
    for job in &active_jobs {
        for _ in 0..JOB_ACTIVE_RANGES {
            active.push(within(scheduler.take(job, 1)).await.unwrap());
        }
    }
    assert_eq!(active.len(), PROCESS_ACTIVE_RANGES);

    let waiting_jobs: [_; 4] = std::array::from_fn(|_| RangeCapacity::job());
    let mut queued = Vec::new();
    for job in &waiting_jobs {
        for _ in 0..JOB_QUEUED_RANGES {
            let mut request = Box::pin(scheduler.take(job, 1));
            expect_pending(request.as_mut()).await;
            queued.push(request);
        }
    }
    assert_eq!(queued.len(), PROCESS_QUEUED_RANGES);
    let another = RangeCapacity::job();
    assert!(matches!(
        within(scheduler.take(&another, 1)).await,
        Err(StorageFailure::Limit(LimitAxis::ProcessQueue))
    ));
    drop(active.pop());
    within(queued.pop().unwrap()).await.unwrap();
}

#[tokio::test]
async fn process_buffer_limit_queues_below_the_active_range_limit() {
    let scheduler = Arc::new(RangeScheduler::default());
    let jobs = [RangeCapacity::job(), RangeCapacity::job()];
    let mut active = Vec::new();
    for job in &jobs {
        for _ in 0..JOB_ACTIVE_RANGES {
            active.push(within(scheduler.take(job, MAX_RANGE_BYTES)).await.unwrap());
        }
    }
    assert_eq!(
        active.len() as u32 * MAX_RANGE_BYTES,
        PROCESS_RANGE_BUFFER_BYTES
    );
    assert!(active.len() < PROCESS_ACTIVE_RANGES);
    let another = RangeCapacity::job();
    let mut queued = Box::pin(scheduler.take(&another, 1));
    expect_pending(queued.as_mut()).await;
    drop(active.pop());
    within(queued).await.unwrap();
}

#[tokio::test]
async fn loopback_lists_and_reads_exact_ranges_from_the_same_witness() {
    let directory = TempDir::new().unwrap();
    fs::write(directory.path().join("source"), b"0123456789").unwrap();
    fs::create_dir(directory.path().join("child")).unwrap();
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("loopback", "1"), || open_directory(directory.path()))
        .unwrap();
    let browse = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let mut request = ListRequest {
        scope: browse,
        directory: locator(""),
        max_entries: 1,
        continuation: None,
    };
    let first = access.list(request.clone()).await.unwrap();
    assert_eq!(first.usage.logical_requests, 1);
    assert_eq!(first.usage.physical_attempts, 1);
    request.continuation = first.value.continuation;
    assert!(request.continuation.is_some());
    let other_operation = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let mut wrong_scope = request.clone();
    wrong_scope.scope = other_operation;
    assert_eq!(
        access.list(wrong_scope).await.unwrap_err().reason,
        StorageFailure::Protocol,
    );
    let second = access.list(request).await.unwrap();
    assert!(second.value.continuation.is_none());
    let mut entries = first.value.entries;
    entries.extend(second.value.entries);
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    assert_eq!(
        entries,
        [
            EntryObservation {
                name: "child".into(),
                kind: EntryKind::Directory,
                hdfs: None,
                attributes: None,
                #[cfg(feature = "s3")]
                s3: None,
            },
            EntryObservation {
                name: "source".into(),
                kind: EntryKind::File,
                hdfs: None,
                attributes: None,
                #[cfg(feature = "s3")]
                s3: None,
            },
        ],
    );

    let read = scope(&access, session, OPEN_ENVELOPE);
    let file = witness(&access, read, "source").await;
    let request = |offset, length| ReadRangeRequest {
        scope: read,
        file: file.clone(),
        offset,
        length,
    };
    let (left, right) = tokio::join!(
        access.read_range(request(1, 4)),
        access.read_range(request(7, 3))
    );
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(left.value.as_bytes(), b"1234");
    assert_eq!(right.value.as_bytes(), b"789");
    assert_eq!(left.usage.source_bytes, 4);
    assert_eq!(right.usage.source_bytes, 3);
    assert_eq!(left.usage.wire_bytes + right.usage.wire_bytes, 0);

    fs::write(directory.path().join("source"), b"replacement").unwrap();
    let updated = witness(&access, read, "source").await;
    assert_ne!(file.witness, updated.witness);
    let error = access.read_range(request(0, 1)).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::SourceChanged);
    assert_eq!(error.usage.physical_attempts, 1);
    assert_eq!(error.usage.source_bytes, 0);

    access.finish_operation(read.operation);
    assert_eq!(
        access.read_range(request(0, 1)).await.unwrap_err().reason,
        StorageFailure::Canceled,
    );
}

#[tokio::test]
async fn loopback_does_not_follow_symlinks() {
    let directory = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("outside");
    fs::write(&outside_file, b"outside the loopback root").unwrap();
    std::os::unix::fs::symlink(outside_file, directory.path().join("alias")).unwrap();
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("loopback", "1"), || open_directory(directory.path()))
        .unwrap();
    let read = scope(&access, session, OPEN_ENVELOPE);
    let result = access
        .stat(StatRequest {
            scope: read,
            locator: locator("alias"),
            kind: StatKind::FileWitness,
        })
        .await;
    assert!(matches!(
        result.unwrap_err().reason,
        StorageFailure::UnsupportedSource(UnsupportedSource::Symlink)
            | StorageFailure::PermissionDenied
    ));
    assert!(RemoteLocator::relative("../other".into()).is_err());
}

#[tokio::test]
async fn a_range_reply_holds_its_slot_until_the_caller_finishes_with_it() {
    let directory = TempDir::new().unwrap();
    fs::write(directory.path().join("source"), b"test").unwrap();
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("loopback", "1"), || open_directory(directory.path()))
        .unwrap();
    let read = scope(&access, session, OPEN_ENVELOPE);
    let file = witness(&access, read, "source").await;
    let request = || ReadRangeRequest {
        scope: read,
        file: file.clone(),
        offset: 0,
        length: 4,
    };
    let mut replies = Vec::new();
    for _ in 0..JOB_ACTIVE_RANGES {
        replies.push(within(access.read_range(request())).await.unwrap());
    }
    let mut next = Box::pin(access.read_range(request()));
    expect_pending(next.as_mut()).await;
    drop(replies.pop());
    assert_eq!(within(next).await.unwrap().value.as_bytes(), b"test");

    replies.push(within(access.read_range(request())).await.unwrap());
    let mut canceled = Box::pin(access.read_range(request()));
    expect_pending(canceled.as_mut()).await;
    access.cancel_operation(read.operation);
    let error = within(canceled).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::Canceled);
    assert_eq!(error.usage, OperationUsage::default());
}

struct StatBackend<F> {
    stat: F,
    drained: Option<Arc<AtomicBool>>,
}

impl<F> StatBackend<F> {
    fn new(stat: F) -> Self {
        Self {
            stat,
            drained: None,
        }
    }

    fn track_drain(mut self, drained: Arc<AtomicBool>) -> Self {
        self.drained = Some(drained);
        self
    }
}

impl<F, Work> Backend for StatBackend<F>
where
    F: Fn(IoContext) -> Work + Send + Sync + 'static,
    Work: Future<Output = Result<EntryStat, StorageFailure>> + Send + 'static,
{
    fn list(&self, _: ListRequest, _: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async { Err(StorageFailure::Protocol) })
    }

    fn stat(&self, _: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin((self.stat)(io))
    }

    fn read_range(&self, _: ReadRangeRequest, _: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async { Err(StorageFailure::Protocol) })
    }

    fn drain(&self) {
        if let Some(drained) = &self.drained {
            drained.store(true, Ordering::Release);
        }
    }
}

fn directory_stat() -> EntryStat {
    EntryStat {
        kind: EntryKind::Directory,
        witness: None,
        hdfs: None,
        attributes: None,
    }
}

#[tokio::test]
async fn counters_are_shared_across_calls_and_report_the_failed_attempts() {
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("counting", "1"), || {
            StatBackend::new(|io: IoContext| async move {
                io.request()?;
                io.attempt()?;
                Ok(directory_stat())
            })
        })
        .unwrap();
    let operation = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    for _ in 0..64 {
        let reply = access.stat(stat_request(operation)).await.unwrap();
        assert_eq!(reply.usage.logical_requests, 1);
    }
    let logical = access.stat(stat_request(operation)).await.unwrap_err();
    assert_eq!(
        logical.reason,
        StorageFailure::Limit(LimitAxis::LogicalRequests)
    );
    assert_eq!(logical.usage, OperationUsage::default());

    let session = access
        .session(key("retry", "1"), || {
            StatBackend::new(|io: IoContext| async move {
                io.request()?;
                for _ in 0..193 {
                    io.attempt()?;
                }
                Ok(directory_stat())
            })
        })
        .unwrap();
    let retry = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let physical = access.stat(stat_request(retry)).await.unwrap_err();
    assert_eq!(
        physical.reason,
        StorageFailure::Limit(LimitAxis::PhysicalAttempts)
    );
    assert_eq!(physical.usage.logical_requests, 1);
    assert_eq!(physical.usage.physical_attempts, 192);
}

#[tokio::test]
async fn byte_limits_use_actual_consumption_and_refuse_over_budget_io() {
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("bytes", "1"), || {
            StatBackend::new(|io: IoContext| async move {
                let mut source = io.source_io(4 * 1024 * 1024)?;
                source.consumed(1)?;
                drop(source);
                let mut source = io.source_io(4 * 1024 * 1024 - 1)?;
                source.consumed(4 * 1024 * 1024 - 1)?;
                drop(source);
                let mut wire = io.wire_io(16 * 1024 * 1024)?;
                wire.consumed(16 * 1024 * 1024)?;
                io.wire_io(1)?;
                Ok(directory_stat())
            })
        })
        .unwrap();
    let read = scope(&access, session, PHYSICAL_READ_ENVELOPE);
    let wire = access.stat(stat_request(read)).await.unwrap_err();
    assert_eq!(wire.reason, StorageFailure::Limit(LimitAxis::WireBytes));
    assert_eq!(wire.usage.source_bytes, 4 * 1024 * 1024);
    assert_eq!(wire.usage.wire_bytes, 16 * 1024 * 1024);
    let source = access.stat(stat_request(read)).await.unwrap_err();
    assert_eq!(source.reason, StorageFailure::Limit(LimitAxis::SourceBytes));
    assert_eq!(source.usage, OperationUsage::default());
}

#[tokio::test]
async fn rejects_a_range_that_cannot_fit_the_operation_even_with_slots_free() {
    let directory = TempDir::new().unwrap();
    File::create(directory.path().join("source"))
        .unwrap()
        .set_len(u64::from(MAX_RANGE_BYTES))
        .unwrap();
    let access = StorageAccess::new().unwrap();
    let backend = open_directory(directory.path());
    let session = access.session(key("loopback", "1"), || backend).unwrap();
    let read = scope(&access, session, PHYSICAL_READ_ENVELOPE);
    let file = witness(&access, read, "source").await;
    let error = access
        .read_range(ReadRangeRequest {
            scope: read,
            file,
            offset: 0,
            length: MAX_RANGE_BYTES,
        })
        .await
        .unwrap_err();
    assert_eq!(error.reason, StorageFailure::Limit(LimitAxis::SourceBytes));
    assert_eq!(error.usage, OperationUsage::default());
}

#[tokio::test]
async fn rejects_bad_range_lengths_and_offsets_before_backend_io() {
    let directory = TempDir::new().unwrap();
    fs::write(directory.path().join("source"), b"test").unwrap();
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("loopback", "1"), || open_directory(directory.path()))
        .unwrap();
    let read = scope(&access, session, OPEN_ENVELOPE);
    let file = witness(&access, read, "source").await;
    for (offset, length, reason) in [
        (0, 0, StorageFailure::Limit(LimitAxis::RangeLength)),
        (
            0,
            MAX_RANGE_BYTES + 1,
            StorageFailure::Limit(LimitAxis::RangeLength),
        ),
        (3, 2, StorageFailure::Protocol),
        (u64::MAX, 2, StorageFailure::Protocol),
    ] {
        let error = access
            .read_range(ReadRangeRequest {
                scope: read,
                file: file.clone(),
                offset,
                length,
            })
            .await
            .unwrap_err();
        assert_eq!(error.reason, reason);
        assert_eq!(error.usage, OperationUsage::default());
    }
}

struct NotifyOnDrop(Arc<Notify>);

impl Drop for NotifyOnDrop {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

#[tokio::test]
async fn cancellation_drops_in_flight_backend_work() {
    let directory = TempDir::new().unwrap();
    fs::write(directory.path().join("source"), b"test").unwrap();
    let entered = Arc::new(Notify::new());
    let dropped = Arc::new(Notify::new());
    let access = StorageAccess::new().unwrap();
    let backend = open_directory(directory.path());
    let observer = access.session(key("observer", "1"), || backend).unwrap();
    let observation = scope(&access, observer, OPEN_ENVELOPE);
    let file = witness(&access, observation, "source").await;
    let session = access
        .session(key("loopback", "1"), || {
            let (entered, dropped) = (entered.clone(), dropped.clone());
            open_directory(directory.path()).with_fault(move || {
                let (entered, dropped) = (entered.clone(), dropped.clone());
                Box::pin(async move {
                    let _retire = NotifyOnDrop(dropped);
                    assert_eq!(std::thread::current().name(), Some("prisena-storage-io"));
                    entered.notify_one();
                    pending().await
                })
            })
        })
        .unwrap();
    let op = scope(&access, session, OPEN_ENVELOPE);
    let mut call = Box::pin(access.read_range(ReadRangeRequest {
        scope: op,
        file,
        offset: 0,
        length: 4,
    }));
    expect_pending(call.as_mut()).await;
    within(entered.notified()).await;
    access.cancel_operation(op.operation);
    assert_eq!(
        within(call).await.unwrap_err().reason,
        StorageFailure::Canceled
    );
    within(dropped.notified()).await;
}

#[tokio::test]
async fn cancellation_drains_already_started_blocking_work_before_reporting_usage() {
    let entered = Arc::new(Notify::new());
    let (release, wait_for_release) = mpsc::channel::<()>();
    let wait_for_release = Arc::new(Mutex::new(Some(wait_for_release)));
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("blocking", "1"), || {
            let entered = entered.clone();
            StatBackend::new(move |io: IoContext| {
                let entered = entered.clone();
                let receive = lock(&wait_for_release).take().unwrap();
                async move {
                    io.run_blocking(move |io| {
                        io.request()?;
                        io.attempt()?;
                        entered.notify_one();
                        receive.recv_timeout(TEST_TIMEOUT).unwrap();
                        Ok(directory_stat())
                    })
                    .await
                }
            })
        })
        .unwrap();
    let op = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let mut call = Box::pin(access.stat(stat_request(op)));
    expect_pending(call.as_mut()).await;
    within(entered.notified()).await;
    access.invalidate_trust(session);
    expect_pending(call.as_mut()).await;
    release.send(()).unwrap();
    let error = within(call).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::TrustChanged);
    assert_eq!(error.usage.physical_attempts, 1);
}

#[tokio::test]
async fn deadline_and_fault_are_typed_and_preserve_per_call_usage() {
    let access = StorageAccess::new().unwrap();
    let session = access
        .session(key("deadline", "1"), || {
            StatBackend::new(|io: IoContext| async move {
                io.request()?;
                io.attempt()?;
                pending().await
            })
        })
        .unwrap();
    let op = RequestScope {
        session,
        operation: access
            .begin_operation(
                session,
                LIST_DIRECTORY_ENVELOPE,
                Some(Instant::now() + Duration::from_millis(250)),
            )
            .unwrap(),
    };
    let error = within(access.stat(stat_request(op))).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::Deadline);
    assert_eq!(error.usage.physical_attempts, 1);
    access.finish_operation(op.operation);
    let late = access.stat(stat_request(op)).await.unwrap_err();
    assert_eq!(late.reason, StorageFailure::Deadline);
    assert_eq!(late.usage, OperationUsage::default());

    let directory = TempDir::new().unwrap();
    let session = access
        .session(key("fault", "1"), || {
            open_directory(directory.path())
                .with_fault(|| Box::pin(async { Err(StorageFailure::EndpointUnavailable) }))
        })
        .unwrap();
    let op = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    let error = access.stat(stat_request(op)).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::EndpointUnavailable);
    assert_eq!(error.usage, OperationUsage::default());
}

#[tokio::test]
async fn draining_admits_no_new_operation_and_old_handles_cannot_target_replacement() {
    let directory = TempDir::new().unwrap();
    let access = StorageAccess::new().unwrap();
    let make_backend = || open_directory(directory.path());
    let session = access.session(key("loopback", "1"), make_backend).unwrap();
    assert_eq!(
        access.session(key("loopback", "1"), make_backend).unwrap(),
        session
    );
    let existing = scope(&access, session, LIST_DIRECTORY_ENVELOPE);

    access.drain_session(session);
    assert_eq!(
        access
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::CredentialUnavailable,
    );
    assert_eq!(
        access
            .stat(stat_request(existing))
            .await
            .unwrap()
            .value
            .kind,
        EntryKind::Directory
    );

    let replacement = access.session(key("loopback", "1"), make_backend).unwrap();
    assert_ne!(replacement, session);
    let wrong_scope = RequestScope {
        session: replacement,
        operation: existing.operation,
    };
    assert_eq!(
        access
            .stat(stat_request(wrong_scope))
            .await
            .unwrap_err()
            .reason,
        StorageFailure::PermissionDenied,
    );
    access.finish_operation(existing.operation);
    access.revoke_session(replacement);
    assert_eq!(
        access
            .begin_operation(replacement, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::Revoked,
    );
}

#[tokio::test]
async fn idle_expiry_drops_the_backend_and_closes_its_session_handle() {
    let idle = Duration::from_millis(50);
    let access = StorageAccess::with_idle_timeout(idle).unwrap();
    let dropped = Arc::new(Notify::new());
    let session = access
        .session(key("idle", "1"), || {
            let retire = NotifyOnDrop(dropped.clone());
            StatBackend::new(move |_| {
                let _hold = &retire;
                async { Ok(directory_stat()) }
            })
        })
        .unwrap();
    let active = scope(&access, session, LIST_DIRECTORY_ENVELOPE);
    assert!(
        tokio::time::timeout(idle * 2, dropped.notified())
            .await
            .is_err()
    );
    access.finish_operation(active.operation);
    within(dropped.notified()).await;
    assert_eq!(
        access
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, None)
            .unwrap_err()
            .reason,
        StorageFailure::Revoked,
    );
}

struct WakeOnReply(Arc<Notify>);

impl Wake for WakeOnReply {
    fn wake(self: Arc<Self>) {
        self.0.notify_one();
    }
}

#[tokio::test]
async fn revocation_fences_a_completed_range_before_the_caller_receives_it() {
    let directory = TempDir::new().unwrap();
    fs::write(directory.path().join("source"), b"test").unwrap();
    let access = StorageAccess::new().unwrap();
    let observer = open_directory(directory.path());
    let observer = access.session(key("observer", "1"), || observer).unwrap();
    let observation = scope(&access, observer, OPEN_ENVELOPE);
    let file = witness(&access, observation, "source").await;

    let release = Arc::new(Notify::new());
    let ready = Arc::new(Notify::new());
    let backend = open_directory(directory.path()).with_fault({
        let release = release.clone();
        move || {
            let release = release.clone();
            Box::pin(async move {
                release.notified().await;
                Ok(())
            })
        }
    });
    let session = access.session(key("loopback", "1"), || backend).unwrap();
    let op = scope(&access, session, OPEN_ENVELOPE);
    let mut call = Box::pin(access.read_range(ReadRangeRequest {
        scope: op,
        file,
        offset: 0,
        length: 4,
    }));
    let waker = Waker::from(Arc::new(WakeOnReply(ready.clone())));
    assert!(
        call.as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    release.notify_one();
    within(ready.notified()).await;

    access.revoke_session(session);
    let error = within(call).await.unwrap_err();
    assert_eq!(error.reason, StorageFailure::Revoked);
    assert_eq!(error.usage.source_bytes, 4);
}

#[tokio::test]
async fn draining_releases_idle_resources_and_serializes_sign_in_with_replacements() {
    let access = StorageAccess::new().unwrap();
    let entered_old = Arc::new(Notify::new());
    let release_old = Arc::new(Notify::new());
    let drained = Arc::new(AtomicBool::new(false));
    let old = access
        .session(key("shared", "1"), || {
            let entered_old = entered_old.clone();
            let release_old = release_old.clone();
            StatBackend::new(move |io: IoContext| {
                let entered_old = entered_old.clone();
                let release_old = release_old.clone();
                async move {
                    let _permit = io.sign_in().await?;
                    entered_old.notify_one();
                    release_old.notified().await;
                    Ok(directory_stat())
                }
            })
            .track_drain(drained.clone())
        })
        .unwrap();
    let old_scope = scope(&access, old, LIST_DIRECTORY_ENVELOPE);
    let mut old_call = Box::pin(access.stat(stat_request(old_scope)));
    expect_pending(old_call.as_mut()).await;
    within(entered_old.notified()).await;
    access.drain_session(old);
    assert!(drained.load(Ordering::Acquire));

    let checked_new = Arc::new(Notify::new());
    let blocked = Arc::new(AtomicBool::new(false));
    let replacement = access
        .session(key("shared", "1"), || {
            let checked_new = checked_new.clone();
            let blocked = blocked.clone();
            StatBackend::new(move |io: IoContext| {
                let checked_new = checked_new.clone();
                let blocked = blocked.clone();
                async move {
                    let mut sign_in = Box::pin(io.sign_in());
                    let first_poll = poll_fn(|cx| Poll::Ready(sign_in.as_mut().poll(cx))).await;
                    blocked.store(first_poll.is_pending(), Ordering::Release);
                    checked_new.notify_one();
                    let _permit = match first_poll {
                        Poll::Pending => sign_in.await?,
                        Poll::Ready(permit) => permit?,
                    };
                    Ok(directory_stat())
                }
            })
        })
        .unwrap();
    assert_ne!(replacement, old);
    let replacement_scope = scope(&access, replacement, LIST_DIRECTORY_ENVELOPE);
    let mut new_call = Box::pin(access.stat(stat_request(replacement_scope)));
    expect_pending(new_call.as_mut()).await;
    within(checked_new.notified()).await;
    assert!(blocked.load(Ordering::Acquire));

    release_old.notify_one();
    assert_eq!(within(old_call).await.unwrap().usage.sign_ins, 1);
    assert_eq!(within(new_call).await.unwrap().usage.sign_ins, 1);
}

#[tokio::test]
async fn sign_in_cap_is_shared_by_revisions_of_one_connection() {
    let access = StorageAccess::new().unwrap();
    let sign_in = || {
        StatBackend::new(|io: IoContext| async move {
            let _permit = io.sign_in().await?;
            Ok(directory_stat())
        })
    };
    let first = access.session(key("shared", "1"), sign_in).unwrap();
    let second = access.session(key("shared", "2"), sign_in).unwrap();
    let independent = access.session(key("independent", "1"), sign_in).unwrap();
    let first = scope(&access, first, LIST_DIRECTORY_ENVELOPE);
    let second = scope(&access, second, LIST_DIRECTORY_ENVELOPE);
    let independent = scope(&access, independent, LIST_DIRECTORY_ENVELOPE);
    for op in [first, second, first, second] {
        let reply = access.stat(stat_request(op)).await.unwrap();
        assert_eq!(reply.usage.sign_ins, 1);
    }
    let error = access.stat(stat_request(first)).await.unwrap_err();
    assert_eq!(
        error.reason,
        StorageFailure::Limit(LimitAxis::SignInAttempts)
    );
    assert_eq!(error.usage.sign_ins, 0);
    assert_eq!(
        access
            .stat(stat_request(independent))
            .await
            .unwrap()
            .usage
            .sign_ins,
        1
    );
}
