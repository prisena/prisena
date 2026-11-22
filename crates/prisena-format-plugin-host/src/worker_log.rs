//! Host observations for one launch attempt, independent of the business lanes.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{DeveloperDetailV1, StartupAdmissionDiagnosticCode};
use prisena_worker_diagnostics::failure_log::{
    CallbackPermit, DevelopmentText, FailureLogRecord, FailureScope, LogFrame, MAX_FRAME_BYTES,
    READY,
};

use crate::memory_ceiling::MemoryCeiling;

const MAX_RECORDS: usize = 512;
const MAX_DEVELOPMENT_GRANTS: usize = 512;
const MAX_EARLY_RECORDS: usize = 32;
const RETENTION: Duration = Duration::from_secs(15 * 60);
const RECORDS_PER_SECOND: usize = 500;

/// A status actually observed by the Host's process reaper.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerExit {
    Status(i32),
    Signal(i32),
}

impl WorkerExit {
    pub(crate) fn from_wait_status(status: libc::c_int) -> Option<Self> {
        if libc::WIFEXITED(status) {
            Some(Self::Status(libc::WEXITSTATUS(status)))
        } else if libc::WIFSIGNALED(status) {
            Some(Self::Signal(libc::WTERMSIG(status)))
        } else {
            None
        }
    }
}

/// A finite lifecycle observation. No raw process output is stored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerLogEvent {
    Confined,
    Started,
    StartFailed(StartupAdmissionDiagnosticCode),
    ConnectionLost,
    Exited {
        exit: WorkerExit,
        /// The Host successfully requested SIGKILL before reaping the child.
        /// This cannot establish which sender caused the exit in a race.
        host_kill_requested: bool,
    },
    Failure(Arc<WorkerFailureObservation>),
    DevelopmentNote(Arc<WorkerDevelopmentNote>),
}

/// These are Worker-local references. Only the Host can associate them with
/// an authorized Window or a particular retained projection invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerFailureScope {
    Job(String),
    Projection(String),
    Worker,
}

impl From<FailureScope<'_>> for WorkerFailureScope {
    fn from(scope: FailureScope<'_>) -> Self {
        match scope {
            FailureScope::Job(job) => Self::Job(job.to_owned()),
            FailureScope::Projection(session) => Self::Projection(session.to_owned()),
            FailureScope::Worker => Self::Worker,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerFailureObservation {
    pub scope: WorkerFailureScope,
    pub operation: String,
    pub code: String,
    pub subject: String,
    pub origin: Option<String>,
    pub panic: bool,
    pub developer_detail: Option<DeveloperDetailV1>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerDevelopmentNote {
    pub scope: WorkerFailureScope,
    pub operation: String,
    pub detail: DeveloperDetailV1,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerLogRecord {
    pub sequence: u64,
    pub event: WorkerLogEvent,
}

/// Internal Host snapshot. Native presentation filters records by Window.
#[derive(Debug)]
pub struct WorkerLogSnapshot {
    pub attempt: u64,
    pub epoch_reference: Option<String>,
    pub records: Vec<WorkerLogRecord>,
    pub lost_records: u64,
    pub coverage_gap: bool,
    pub transport_unavailable: bool,
}

/// The chosen log and the selectable attempt references at the same observation.
#[derive(Debug)]
pub struct WorkerLogSelection {
    pub snapshot: WorkerLogSnapshot,
    pub latest_attempt: u64,
    pub previous_attempt: Option<u64>,
}

#[derive(Default)]
struct Ring {
    last_sequence: u64,
    memory_limit_recorded: bool,
    records: VecDeque<WorkerLogRecord>,
    grants: VecDeque<DevelopmentGrant>,
    early: VecDeque<EarlyDevelopmentEvent>,
}

type JobAcceptance = OnceLock<Option<String>>;

/// The grant is registered from the Host's verified source before Submit.
/// Its owner resolves it with the actual Job channel's acknowledgement.
pub(crate) struct PendingLogJob(Arc<JobAcceptance>);

impl PendingLogJob {
    pub(crate) fn accept(&self, worker_job: &str) {
        let _ = self.0.set(Some(worker_job.to_owned()));
    }
}

impl Drop for PendingLogJob {
    fn drop(&mut self) {
        let _ = self.0.set(None);
    }
}

enum DevelopmentGrant {
    Job {
        request: u64,
        operation: String,
        accepted: Arc<JobAcceptance>,
    },
    Projection {
        transfer: String,
        operation: String,
        session: String,
    },
}

enum DevelopmentAdmission {
    Withhold,
    Admit,
    BeforeAcknowledgement(Arc<JobAcceptance>),
}

struct EarlyDevelopmentEvent {
    worker_job: String,
    accepted: Arc<JobAcceptance>,
    event: WorkerLogEvent,
}

impl Ring {
    fn admits(
        &self,
        permit: CallbackPermit<'_>,
        scope: FailureScope<'_>,
        operation: &str,
    ) -> DevelopmentAdmission {
        self.grants
            .iter()
            .rev()
            .find_map(|grant| match (grant, permit, scope) {
                (
                    DevelopmentGrant::Job {
                        request,
                        operation: granted,
                        accepted,
                    },
                    CallbackPermit::Job(number),
                    FailureScope::Job(job),
                ) if *request == number && granted == operation => Some(match accepted.get() {
                    Some(known) if known.as_deref() == Some(job) => DevelopmentAdmission::Admit,
                    Some(_) => DevelopmentAdmission::Withhold,
                    None => DevelopmentAdmission::BeforeAcknowledgement(Arc::clone(accepted)),
                }),
                (
                    DevelopmentGrant::Projection {
                        transfer,
                        operation: granted,
                        session,
                    },
                    CallbackPermit::Projection(received),
                    FailureScope::Projection(projected),
                ) if transfer == received && granted == operation && session == projected => {
                    Some(DevelopmentAdmission::Admit)
                }
                _ => None,
            })
            .unwrap_or(DevelopmentAdmission::Withhold)
    }
}

fn without_developer_text(event: WorkerLogEvent) -> Option<WorkerLogEvent> {
    match event {
        WorkerLogEvent::Failure(observation) => {
            let mut observation = Arc::unwrap_or_clone(observation);
            observation.developer_detail = None;
            Some(WorkerLogEvent::Failure(Arc::new(observation)))
        }
        _ => None,
    }
}

/// The reader and reaper hold the exact attempt's log, even during cleanup.
pub(crate) struct WorkerLog {
    pub(crate) attempt: u64,
    pub(crate) epoch_reference: OnceLock<String>,
    ended: OnceLock<Instant>,
    memory: OnceLock<Arc<MemoryCeiling>>,
    exit: OnceLock<(WorkerExit, bool)>,
    ring: Mutex<Ring>,
    lost: AtomicU64,
    grant_gap: AtomicBool,
    transport_unavailable: AtomicBool,
}

impl WorkerLog {
    pub(crate) fn new(attempt: u64) -> Self {
        Self {
            attempt,
            epoch_reference: OnceLock::new(),
            ended: OnceLock::new(),
            memory: OnceLock::new(),
            exit: OnceLock::new(),
            ring: Mutex::default(),
            lost: AtomicU64::new(0),
            grant_gap: AtomicBool::new(false),
            transport_unavailable: AtomicBool::new(false),
        }
    }

    pub(crate) fn attach_memory(&self, memory: &Arc<MemoryCeiling>) {
        let _ = self.memory.set(Arc::clone(memory));
    }

    pub(crate) fn memory(&self) -> Option<&MemoryCeiling> {
        self.memory.get().map(Arc::as_ref)
    }

    fn settle_memory_limit(&self, ring: &mut Ring) {
        if !ring.memory_limit_recorded
            && let Some(source) = self.memory().and_then(MemoryCeiling::cause)
        {
            ring.memory_limit_recorded = true;
            self.push(
                ring,
                WorkerLogEvent::Failure(Arc::new(WorkerFailureObservation {
                    scope: WorkerFailureScope::Worker,
                    operation: String::new(),
                    code: "workerMemoryLimit".into(),
                    subject: source.subject().into(),
                    origin: None,
                    panic: false,
                    developer_detail: None,
                })),
            );
        }
    }

    pub(crate) fn record(&self, event: WorkerLogEvent) {
        // A reader snapshot must never stall supervision or a log producer.
        let Ok(mut ring) = self.ring.try_lock() else {
            self.count_loss(1);
            return;
        };
        self.settle_early(&mut ring);
        self.settle_memory_limit(&mut ring);
        self.push(&mut ring, event);
    }

    fn push(&self, ring: &mut Ring, event: WorkerLogEvent) {
        let Some(sequence) = ring.last_sequence.checked_add(1) else {
            self.count_loss(1);
            return;
        };
        self.make_room(ring);
        ring.records.push_back(WorkerLogRecord { sequence, event });
        ring.last_sequence = sequence;
    }

    fn make_room(&self, ring: &mut Ring) {
        if ring.records.len() + ring.early.len() == MAX_RECORDS {
            ring.records.pop_front();
            self.count_loss(1);
        }
    }

    pub(crate) fn admit_local_job(&self, request: u64, operation: &str) -> Option<PendingLogJob> {
        let accepted = Arc::new(OnceLock::new());
        self.register_grant(DevelopmentGrant::Job {
            request,
            operation: operation.into(),
            accepted: Arc::clone(&accepted),
        })
        .then_some(PendingLogJob(accepted))
    }

    pub(crate) fn admit_local_projection(&self, transfer: &str, operation: &str, session: &str) {
        self.register_grant(DevelopmentGrant::Projection {
            transfer: transfer.into(),
            operation: operation.into(),
            session: session.into(),
        });
    }

    fn register_grant(&self, grant: DevelopmentGrant) -> bool {
        let Ok(mut ring) = self.ring.try_lock() else {
            self.grant_gap.store(true, Ordering::Relaxed);
            return false;
        };
        if ring.grants.len() == MAX_DEVELOPMENT_GRANTS {
            ring.grants.pop_front();
            self.grant_gap.store(true, Ordering::Relaxed);
        }
        ring.grants.push_back(grant);
        true
    }

    fn record_development(
        &self,
        scope: FailureScope<'_>,
        operation: &str,
        text: DevelopmentText<'_>,
        make_event: impl FnOnce(Option<DeveloperDetailV1>) -> Option<WorkerLogEvent>,
    ) {
        let Ok(mut ring) = self.ring.try_lock() else {
            self.count_loss(1);
            return;
        };
        self.settle_early(&mut ring);
        let admission = ring.admits(text.permit, scope, operation);
        let retains = !matches!(admission, DevelopmentAdmission::Withhold);
        let detail = retains.then(|| DeveloperDetailV1 {
            message: text.message.to_owned(),
            truncated: text.truncated,
            unclassified: true,
        });
        let Some(event) = make_event(detail) else {
            return;
        };
        if let (DevelopmentAdmission::BeforeAcknowledgement(accepted), FailureScope::Job(job)) =
            (admission, scope)
        {
            if ring.early.len() == MAX_EARLY_RECORDS {
                self.count_loss(1);
                return;
            }
            // The operation's source is known. Wait to expose the observation
            // until the owning Window records the Job from its acknowledgement.
            self.make_room(&mut ring);
            ring.early.push_back(EarlyDevelopmentEvent {
                worker_job: job.into(),
                accepted,
                event,
            });
        } else {
            self.push(&mut ring, event);
        }
    }

    fn settle_early(&self, ring: &mut Ring) {
        for _ in 0..ring.early.len() {
            let Some(early) = ring.early.pop_front() else {
                break;
            };
            match early.accepted.get() {
                None => ring.early.push_back(early),
                Some(accepted) if accepted.as_ref() == Some(&early.worker_job) => {
                    self.push(ring, early.event);
                }
                Some(_) => {
                    if let Some(event) = without_developer_text(early.event) {
                        self.push(ring, event);
                    }
                }
            }
        }
    }

    fn record_failure(&self, record: FailureLogRecord<'_>) {
        let event = |developer_detail| {
            WorkerLogEvent::Failure(Arc::new(WorkerFailureObservation {
                scope: record.scope.into(),
                operation: record.operation.into(),
                code: record.code.into(),
                subject: record.subject.into(),
                origin: record.origin.map(|origin| origin.to_string()),
                panic: record.panic,
                developer_detail,
            }))
        };
        if let Some(text) = record.detail {
            self.record_development(record.scope, record.operation, text, |detail| {
                Some(event(detail))
            });
        } else {
            self.record(event(None));
        }
    }

    pub(crate) fn observe_exit(&self, exit: WorkerExit, host_kill_requested: bool) {
        let _ = self.exit.set((exit, host_kill_requested));
        self.record(WorkerLogEvent::Exited {
            exit,
            host_kill_requested,
        });
    }

    pub(crate) fn unexpected_exit(&self) -> Option<WorkerExit> {
        self.exit
            .get()
            .and_then(|(exit, requested)| (!requested).then_some(*exit))
    }

    fn count_loss(&self, count: u64) {
        let _ = self
            .lost
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |lost| {
                Some(lost.saturating_add(count))
            });
    }

    pub(crate) fn end(&self) {
        let _ = self.ended.set(Instant::now());
    }

    pub(crate) fn expired(&self) -> bool {
        self.ended
            .get()
            .is_some_and(|ended| ended.elapsed() >= RETENTION)
    }

    pub(crate) fn snapshot(&self) -> WorkerLogSnapshot {
        let mut ring = self
            .ring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.settle_early(&mut ring);
        self.settle_memory_limit(&mut ring);
        WorkerLogSnapshot {
            attempt: self.attempt,
            epoch_reference: self.epoch_reference.get().cloned(),
            records: ring.records.iter().cloned().collect(),
            lost_records: self.lost.load(Ordering::Relaxed),
            coverage_gap: self.grant_gap.load(Ordering::Relaxed),
            transport_unavailable: self.transport_unavailable.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn start_reader(self: &Arc<Self>) -> Option<PipeWriter> {
        let writer = self.try_start_reader();
        if writer.is_err() {
            self.transport_unavailable.store(true, Ordering::Relaxed);
        }
        writer.ok()
    }

    fn try_start_reader(self: &Arc<Self>) -> io::Result<PipeWriter> {
        let (reader, writer) = io::pipe()?;
        let fd = writer.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let log = Arc::clone(self);
        std::thread::Builder::new()
            .name("prisena-worker-log".into())
            .spawn(move || log.read_pipe(reader))?;
        Ok(writer)
    }

    fn read_pipe(&self, mut reader: PipeReader) {
        let mut marker = [0; READY.len()];
        if reader.read_exact(&mut marker).is_err() || &marker != READY {
            self.transport_unavailable.store(true, Ordering::Relaxed);
            return;
        }
        self.record(WorkerLogEvent::Confined);
        let mut reader = BufReader::with_capacity(MAX_FRAME_BYTES, reader);
        let bound = MAX_FRAME_BYTES + 1;
        let mut frame = Vec::with_capacity(bound);
        let mut interval = Instant::now();
        let mut admitted = 0;
        loop {
            frame.clear();
            match (&mut reader)
                .take(bound as u64)
                .read_until(b'\n', &mut frame)
            {
                Ok(0) => return,
                Ok(_) => {}
                Err(_) => break,
            }
            if interval.elapsed() >= Duration::from_secs(1) {
                interval = Instant::now();
                admitted = 0;
            }
            if admitted == RECORDS_PER_SECOND {
                // This frame arrived before the reader had to retire the pipe.
                self.count_loss(1);
                break;
            }
            admitted += 1;
            match LogFrame::decode(&frame) {
                Some(LogFrame::Lost(count)) => self.count_loss(count),
                Some(LogFrame::Failure(record)) => self.record_failure(record),
                Some(LogFrame::DevelopmentNote(note)) => {
                    self.record_development(note.scope, note.operation, note.text, |detail| {
                        Some(WorkerLogEvent::DevelopmentNote(Arc::new(
                            WorkerDevelopmentNote {
                                scope: note.scope.into(),
                                operation: note.operation.into(),
                                detail: detail?,
                            },
                        )))
                    });
                }
                None => break,
            }
        }
        self.transport_unavailable.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn ring_bounds_and_never_waits_for_a_reader() {
        let log = WorkerLog::new(1);
        {
            let _reader = log.ring.lock().unwrap();
            // This would deadlock on a blocking producer.
            log.record(WorkerLogEvent::Confined);
        }
        for _ in 0..MAX_RECORDS + 9 {
            log.record(WorkerLogEvent::Started);
        }
        let result = log.snapshot();
        assert_eq!(result.records.len(), MAX_RECORDS);
        assert_eq!(result.records.first().unwrap().sequence, 10);
        assert_eq!(result.records.last().unwrap().sequence, 521);
        assert_eq!(result.lost_records, 10);
    }

    #[test]
    fn reader_observes_only_the_fixed_marker_and_never_stores_extra_bytes() {
        for (data, observed, unavailable) in [
            (b"ready\n".as_slice(), true, false),
            (b"ready\n\x1b\xff", true, true),
            (b"\xff\xff\xff\xff\xff\xff", false, true),
            (b"read", false, true),
        ] {
            let log = WorkerLog::new(4);
            let (reader, mut writer) = io::pipe().unwrap();
            writer.write_all(data).unwrap();
            drop(writer);
            log.read_pipe(reader);
            let snapshot = log.snapshot();
            assert_eq!(snapshot.attempt, 4);
            assert_eq!(snapshot.records.len(), usize::from(observed));
            assert_eq!(snapshot.transport_unavailable, unavailable);
        }
    }

    #[test]
    fn valid_failure_and_sender_loss_stay_in_the_attempt_that_received_them() {
        let log = WorkerLog::new(7);
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"ready\nL1\t3\nF1\tj\tjob-1\tparquet.open.v1\tparquetCaptureFailed\topen\t0\tcrates/example/src/lib.rs:11:7\n").unwrap();
        drop(writer);
        log.read_pipe(reader);
        let snapshot = log.snapshot();
        assert_eq!(snapshot.lost_records, 3);
        assert_eq!(snapshot.records.len(), 2);
        let WorkerLogEvent::Failure(failure) = &snapshot.records[1].event else {
            panic!("lost the actual failure observation");
        };
        assert_eq!(failure.scope, WorkerFailureScope::Job("job-1".into()));
        assert_eq!(
            failure.origin.as_deref(),
            Some("crates/example/src/lib.rs:11:7")
        );
        assert!(!snapshot.transport_unavailable);
    }

    #[test]
    fn developer_log_requires_a_verified_request_and_its_actual_job_or_session() {
        let log = WorkerLog::new(8);
        let accepted = log.admit_local_job(11, "parquet.open.v1").unwrap();
        let refused = log.admit_local_job(12, "parquet.open.v1").unwrap();
        log.admit_local_projection("projection-1-1", "parquet.schema.v1", "session-1");
        let (reader, mut writer) = io::pipe().unwrap();
        for line in [
            "ready\n",
            "N1\tj\tjob-1\tparquet.open.v1\t11\t0\tadmitted job\n",
            "N1\tj\tjob-2\tparquet.open.v1\t11\t0\tdifferent job\n",
            "N1\tj\tjob-1\tparquet.query.v1\t11\t0\tdifferent operation\n",
            "N1\tj\tjob-3\tparquet.open.v1\t13\t0\tunknown authority\n",
            "P1\tj\tjob-4\tparquet.open.v1\tadapterPanic\tcallback\t1\tcrates/a.rs:1:3\t12\t0\trefused job\n",
            "N1\tp\tsession-1\tparquet.schema.v1\tprojection-1-1\t0\tadmitted Session\n",
            "N1\tp\tsession-2\tparquet.schema.v1\tprojection-1-1\t0\tdifferent Session\n",
        ] {
            writer.write_all(line.as_bytes()).unwrap();
        }
        drop(writer);
        log.read_pipe(reader);
        let notes = |snapshot: WorkerLogSnapshot| {
            snapshot
                .records
                .into_iter()
                .filter_map(|row| match row.event {
                    WorkerLogEvent::DevelopmentNote(note) => Some(note.detail.message.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(notes(log.snapshot()), ["admitted Session"]);
        accepted.accept("job-1");
        drop(refused);
        let snapshot = log.snapshot();
        let panic = snapshot
            .records
            .iter()
            .find_map(|row| match &row.event {
                WorkerLogEvent::Failure(failure) if failure.panic => Some(failure),
                _ => None,
            })
            .unwrap();
        assert_eq!(panic.origin.as_deref(), Some("crates/a.rs:1:3"));
        assert!(panic.developer_detail.is_none());
        assert_eq!(notes(snapshot), ["admitted Session", "admitted job"]);
    }

    #[test]
    fn developer_frames_without_a_grant_leave_only_public_panic_metadata() {
        let log = WorkerLog::new(9);
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"ready\nN1\tj\tjob-1\tparquet.open.v1\t1\t0\tprivate note\nP1\tj\tjob-1\tparquet.open.v1\tadapterPanic\tcallback\t1\tcrates/a.rs:1:3\t1\t0\tprivate payload\n").unwrap();
        drop(writer);
        log.read_pipe(reader);
        let snapshot = log.snapshot();
        assert_eq!(snapshot.records.len(), 2);
        let WorkerLogEvent::Failure(observation) = &snapshot.records[1].event else {
            panic!("the safe panic metadata is still admitted");
        };
        assert!(observation.panic);
        assert!(observation.developer_detail.is_none());
        assert_eq!(observation.origin.as_deref(), Some("crates/a.rs:1:3"));
    }

    #[test]
    fn early_developer_observations_share_the_attempt_ring_and_mark_missing_admission() {
        let log = WorkerLog::new(10);
        {
            let _snapshot = log.ring.lock().unwrap();
            assert!(log.admit_local_job(1, "parquet.open.v1").is_none());
        }
        for _ in 0..MAX_RECORDS {
            log.record(WorkerLogEvent::Started);
        }
        let pending = log.admit_local_job(2, "parquet.open.v1").unwrap();
        log.record_failure(FailureLogRecord {
            scope: FailureScope::Job("job-2"),
            operation: "parquet.open.v1",
            code: "adapterPanic",
            subject: "callback",
            origin: None,
            panic: true,
            detail: Some(DevelopmentText {
                permit: CallbackPermit::Job(2),
                message: "early",
                truncated: false,
            }),
        });
        let snapshot = log.snapshot();
        assert!(snapshot.coverage_gap);
        assert_eq!(snapshot.lost_records, 1);
        assert_eq!(snapshot.records.len(), MAX_RECORDS - 1);
        pending.accept("job-2");
        let snapshot = log.snapshot();
        assert_eq!(snapshot.records.len(), MAX_RECORDS);
        assert_eq!(snapshot.lost_records, 1);
    }

    #[test]
    fn retired_attempts_expire_from_their_actual_end() {
        let log = WorkerLog::new(2);
        assert!(!log.expired());
        let old = Instant::now() - RETENTION - Duration::from_secs(1);
        log.ended.set(old).unwrap();
        log.end();
        assert!(log.expired());
    }
}
