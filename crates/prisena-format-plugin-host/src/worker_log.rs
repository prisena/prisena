//! Host observations for one launch attempt, independent of the business lanes.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::StartupAdmissionDiagnosticCode;
use prisena_worker_diagnostics::failure_log::{FailureScope, LogFrame, MAX_FRAME_BYTES, READY};

const MAX_RECORDS: usize = 512;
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
}

/// These are Worker-local references. Only the Host can associate them with
/// an authorized Window or a particular retained projection invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkerFailureScope {
    Job(String),
    Projection(String),
    Worker,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerFailureObservation {
    pub scope: WorkerFailureScope,
    pub operation: String,
    pub code: String,
    pub subject: String,
    pub origin: Option<String>,
    pub panic: bool,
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
    records: VecDeque<WorkerLogRecord>,
}

/// The reader and reaper hold the exact attempt's log, even during cleanup.
pub(crate) struct WorkerLog {
    pub(crate) attempt: u64,
    pub(crate) epoch_reference: OnceLock<String>,
    ended: OnceLock<Instant>,
    exit: OnceLock<(WorkerExit, bool)>,
    ring: Mutex<Ring>,
    lost: AtomicU64,
    transport_unavailable: AtomicBool,
}

impl WorkerLog {
    pub(crate) fn new(attempt: u64) -> Self {
        Self {
            attempt,
            epoch_reference: OnceLock::new(),
            ended: OnceLock::new(),
            exit: OnceLock::new(),
            ring: Mutex::default(),
            lost: AtomicU64::new(0),
            transport_unavailable: AtomicBool::new(false),
        }
    }

    pub(crate) fn record(&self, event: WorkerLogEvent) {
        // A reader snapshot must never stall supervision or a log producer.
        let Ok(mut ring) = self.ring.try_lock() else {
            self.count_loss(1);
            return;
        };
        let Some(sequence) = ring.last_sequence.checked_add(1) else {
            self.count_loss(1);
            return;
        };
        if ring.records.len() == MAX_RECORDS {
            ring.records.pop_front();
            self.count_loss(1);
        }
        ring.records.push_back(WorkerLogRecord { sequence, event });
        ring.last_sequence = sequence;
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
        let ring = self
            .ring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        WorkerLogSnapshot {
            attempt: self.attempt,
            epoch_reference: self.epoch_reference.get().cloned(),
            records: ring.records.iter().cloned().collect(),
            lost_records: self.lost.load(Ordering::Relaxed),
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
                Ok(_)
                    if admitted < RECORDS_PER_SECOND
                        || interval.elapsed() >= Duration::from_secs(1) => {}
                _ => break,
            }
            if interval.elapsed() >= Duration::from_secs(1) {
                interval = Instant::now();
                admitted = 0;
            }
            admitted += 1;
            match LogFrame::decode(&frame) {
                Some(LogFrame::Lost(count)) => self.count_loss(count),
                Some(LogFrame::Failure(record)) => {
                    self.record(WorkerLogEvent::Failure(Arc::new(
                        WorkerFailureObservation {
                            scope: match record.scope {
                                FailureScope::Job(job) => WorkerFailureScope::Job(job.to_owned()),
                                FailureScope::Projection(session) => {
                                    WorkerFailureScope::Projection(session.to_owned())
                                }
                                FailureScope::Worker => WorkerFailureScope::Worker,
                            },
                            operation: record.operation.to_owned(),
                            code: record.code.to_owned(),
                            subject: record.subject.to_owned(),
                            origin: record.origin.map(|origin| origin.to_string()),
                            panic: record.panic,
                        },
                    )));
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
    fn retired_attempts_expire_from_their_actual_end() {
        let log = WorkerLog::new(2);
        assert!(!log.expired());
        let old = Instant::now() - RETENTION - Duration::from_secs(1);
        log.ended.set(old).unwrap();
        log.end();
        assert!(log.expired());
    }
}
