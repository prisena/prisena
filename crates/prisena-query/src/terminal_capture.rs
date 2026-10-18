//! The terminal capture of one started Query attempt (ADR-0180 decisions
//! 10–12). A Run's runtime metrics are frozen only after the producers its
//! execution started have stopped: the Query runtime they run on is shut
//! down within a bound measured from the moment the root stream ended. Every
//! task this execution spawned is then gone, so no operator can register or
//! update a metric any more except through the destructors of the plan the
//! owner still holds. The owner draws the Executed phase and takes the metric
//! inventory with that plan alive, releases it, and only then reads values.
//!
//! The outcome never changes the Run's state: a capture that cannot be
//! proven, kept or frozen is reported beside the Run (`incomplete`,
//! `notKept`), and a cancel that arrives after the Results are in stops only
//! the capture.

use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::run_evidence::{FreezeFailure, FreezeFailureKind, FrozenRuntimeEvidence};

/// The longest a terminal capture waits for producers after the root stream
/// ends (ADR-0180 decision 10).
pub const TERMINAL_BARRIER: Duration = Duration::from_secs(2);

/// How the Run itself ended, decided by its owner before any capture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunEnd {
    Succeeded,
    Failed,
    Canceled,
}

/// Whether the producers' runtime finished stopping within the bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quiescence {
    /// Every task of the runtime was dropped and its workers joined.
    Proven,
    /// The bound passed first; values may still have been changing.
    Unproven,
}

/// A Run's Capture Outcome, apart from its state (ADR-0180 decision 10).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureOutcome {
    /// The Run Input turned runtime metrics off; nothing was traversed.
    NotCollected,
    /// Succeeded and frozen past a proven terminal barrier.
    Complete,
    /// Succeeded, but quiescence could not be proven within the bound.
    Incomplete(IncompleteReason),
    /// Running totals up to the Run's cancel or failure, never complete.
    Partial,
    /// Collected, but nothing was kept.
    NotKept(NotKeptCause),
}

impl CaptureOutcome {
    /// The outcomes whose observations are delivered.
    pub fn keeps_observations(self) -> bool {
        matches!(self, Self::Complete | Self::Incomplete(_) | Self::Partial)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IncompleteReason {
    /// The producers' runtime had not stopped when the bound passed.
    ProducersStillRunning,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotKeptCause {
    /// The observations would exceed the Run's budget; all of them were
    /// discarded and at least this many existed.
    ExceedsBudget {
        budget_bytes: u64,
        at_least_observations: u64,
    },
    /// The engine panicked, or the values could not be read, encoded or
    /// held within the capture's time.
    FreezeFailed,
    /// The reader canceled a succeeded Run while its capture was kept.
    CanceledWhileKeeping,
}

/// One frozen terminal capture. `runtime` holds the encoded operator,
/// observation and summary records exactly when the outcome keeps
/// observations; `executed_instances` then names, for each Executed
/// projection node in order, the operator instance it draws.
#[derive(Debug)]
pub struct TerminalCapture {
    pub outcome: CaptureOutcome,
    pub runtime: Option<FrozenRuntimeEvidence>,
    pub executed_instances: Vec<Option<u32>>,
}

impl TerminalCapture {
    pub(crate) fn classify(
        end: RunEnd,
        quiescence: Quiescence,
        budget_bytes: u64,
        frozen: Option<Result<FrozenRuntimeEvidence, FreezeFailure>>,
        executed_instances: Vec<Option<u32>>,
    ) -> Self {
        let Some(frozen) = frozen else {
            return Self::not_kept_or(CaptureOutcome::NotCollected);
        };
        let runtime = match frozen {
            Ok(runtime) => runtime,
            Err(failure) => {
                let cause = match failure.kind() {
                    FreezeFailureKind::ExceedsBudget => NotKeptCause::ExceedsBudget {
                        budget_bytes,
                        at_least_observations: failure.at_least_observations(),
                    },
                    // The reader's cancel stops a succeeded Run's capture; an
                    // ended Run's capture stops only when its time runs out.
                    FreezeFailureKind::Canceled if end == RunEnd::Succeeded => {
                        NotKeptCause::CanceledWhileKeeping
                    }
                    _ => NotKeptCause::FreezeFailed,
                };
                return Self::not_kept_or(CaptureOutcome::NotKept(cause));
            }
        };
        let outcome = match (end, quiescence) {
            (RunEnd::Succeeded, Quiescence::Proven) => CaptureOutcome::Complete,
            (RunEnd::Succeeded, Quiescence::Unproven) => {
                CaptureOutcome::Incomplete(IncompleteReason::ProducersStillRunning)
            }
            (RunEnd::Failed | RunEnd::Canceled, _) => CaptureOutcome::Partial,
        };
        Self {
            outcome,
            runtime: Some(runtime),
            executed_instances,
        }
    }

    fn not_kept_or(outcome: CaptureOutcome) -> Self {
        Self {
            outcome,
            runtime: None,
            executed_instances: Vec::new(),
        }
    }

    /// A capture its owner did not keep after all, though it was frozen:
    /// for one, the reader canceled a succeeded Run during the wait for its
    /// runtime's last cleanup, which can outlast the barrier's bound
    /// (ADR-0180 decision 11). Its frozen records and links are dropped.
    pub fn not_kept(cause: NotKeptCause) -> Self {
        Self::not_kept_or(CaptureOutcome::NotKept(cause))
    }
}

/// The bound for one attempt's barrier: at most [`TERMINAL_BARRIER`], and
/// never more than half of the Job's cancel drain, so a canceled Run's
/// capture always returns before its Worker gives up on it.
pub fn terminal_barrier_bound(cancel_drain: Duration) -> Duration {
    TERMINAL_BARRIER.min(cancel_drain / 2)
}

/// A Query runtime being shut down on a thread of its own. Dropping a
/// Tokio runtime drops every remaining task and joins its workers and any
/// running blocking work, without a bound; the capture waits for that only
/// until `deadline`. [`Self::finish`] (or dropping this value) then waits
/// for the rest, so the Job still ends only after its runtime is gone.
#[must_use = "finish() joins the runtime's shutdown"]
pub struct RuntimeStop {
    quiescence: Quiescence,
    thread: Option<JoinHandle<()>>,
}

impl RuntimeStop {
    pub fn quiescence(&self) -> Quiescence {
        self.quiescence
    }

    /// Wait until the runtime has stopped completely.
    pub fn finish(mut self) {
        self.join();
    }

    fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            // A panic while dropping the runtime has already been reported
            // by the panic hook; the runtime is gone either way.
            let _ = thread.join();
        }
    }
}

impl Drop for RuntimeStop {
    fn drop(&mut self) {
        self.join();
    }
}

/// Shut `runtime` down and wait until it has stopped or `deadline` passes.
pub fn stop_runtime_within(runtime: tokio::runtime::Runtime, deadline: Instant) -> RuntimeStop {
    let (stopped, signal) = mpsc::sync_channel::<()>(1);
    let spawned = std::thread::Builder::new()
        .name("prisena-query-stop".to_owned())
        .spawn(move || {
            drop(runtime);
            let _ = stopped.send(());
        });
    let thread = match spawned {
        Ok(thread) => thread,
        Err(error) => {
            // Without a thread the runtime closure is lost with the error, so
            // nothing is still running; the bound was simply not observable.
            drop(error);
            return RuntimeStop {
                quiescence: if Instant::now() <= deadline {
                    Quiescence::Proven
                } else {
                    Quiescence::Unproven
                },
                thread: None,
            };
        }
    };
    let quiescence = match signal.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(()) => Quiescence::Proven,
        Err(_) => Quiescence::Unproven,
    };
    let mut stop = RuntimeStop {
        quiescence,
        thread: Some(thread),
    };
    if quiescence == Quiescence::Proven {
        stop.join();
    }
    stop
}
