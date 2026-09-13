//! Per-Query cancellation and explicit ownership accounting for this spike.
//!
//! A work guard represents the joinable Query runner, not every DataFusion
//! internal task. Keep it alive until that runner's private Tokio Runtime has
//! been dropped. Joining the runner after ordinary Runtime drop is the engine
//! drain boundary; zero source-read counters alone are not such a boundary.
//! A read guard belongs inside the blocking read closure, so dropping its
//! caller's future cannot make an unfinished blocking read disappear.

use std::future::poll_fn;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub admitted: u64,
    pub active: u64,
    pub finished: u64,
    /// Guards dropped without explicit completion, including canceled errors.
    pub canceled: u64,
    pub rejected: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub cancellation_requested: bool,
    pub work: Counts,
    pub reads: Counts,
    pub held_reads: u64,
}

struct State {
    snapshot: Snapshot,
    read_admission_stopped: bool,
    hold_one_read: bool,
    cancellation_waker: Option<Waker>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct Cancellation(Arc<Shared>);

#[derive(Clone, Copy)]
enum Kind {
    Work,
    Read,
}

pub struct Guard {
    cancellation: Cancellation,
    kind: Kind,
    finished: bool,
    retired: bool,
}

impl Cancellation {
    pub fn new(hold_one_read: bool) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                snapshot: Snapshot::default(),
                read_admission_stopped: false,
                hold_one_read,
                cancellation_waker: None,
            }),
            changed: Condvar::new(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // No user code runs while this lock is held. Preserve guard retirement
        // accounting even if a separate panicking runner poisoned the mutex.
        self.0
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state().snapshot
    }

    pub fn admit_work(&self) -> Result<Guard, &'static str> {
        self.admit(Kind::Work)
    }

    pub fn admit_read(&self) -> Result<Guard, &'static str> {
        self.admit(Kind::Read)
    }

    fn admit(&self, kind: Kind) -> Result<Guard, &'static str> {
        let mut state = self.state();
        let stopped = state.read_admission_stopped;
        let canceled = state.snapshot.cancellation_requested;
        let counts = counts_mut(&mut state.snapshot, kind);
        if stopped {
            counts.rejected += 1;
            return Err(if canceled {
                "query canceled"
            } else {
                "query read admission stopped"
            });
        }
        counts.admitted += 1;
        counts.active += 1;
        self.0.changed.notify_all();
        Ok(Guard {
            cancellation: self.clone(),
            kind,
            finished: false,
            retired: false,
        })
    }

    /// Closes admission and returns one coherent snapshot of active ownership.
    pub fn cancel(&self) -> Snapshot {
        let (snapshot, waker) = {
            let mut state = self.state();
            // Once the sole runner has retired, a late Cancel cannot rewrite
            // its terminal result. Return the already-terminal snapshot.
            if state.snapshot.work.admitted != 0 && state.snapshot.work.active == 0 {
                return state.snapshot;
            }
            state.read_admission_stopped = true;
            state.snapshot.cancellation_requested = true;
            (state.snapshot, state.cancellation_waker.take())
        };
        self.0.changed.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
        snapshot
    }

    /// An execution error/deadline stops new reads and releases a probe hold,
    /// without claiming that the host requested cancellation. Explicit Cancel
    /// can still win while this failed execution's Runtime is draining.
    pub fn stop_reads(&self) {
        self.state().read_admission_stopped = true;
        self.0.changed.notify_all();
    }

    /// One waiter: the owning Query future's cancellation select branch.
    pub async fn cancelled(&self) {
        poll_fn(|cx| {
            let mut state = self.state();
            if state.snapshot.cancellation_requested {
                Poll::Ready(())
            } else {
                state.cancellation_waker = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }

    /// Waits for explicit guards only. The caller must separately join the
    /// runner whose private Runtime has been dropped before reporting drain.
    pub fn wait_drained(&self, timeout: Duration) -> Result<Snapshot, &'static str> {
        let (state, _) = self
            .0
            .changed
            .wait_timeout_while(self.state(), timeout, |state| {
                state.snapshot.work.active != 0 || state.snapshot.reads.active != 0
            })
            .unwrap_or_else(|error| error.into_inner());
        if state.snapshot.work.active != 0 || state.snapshot.reads.active != 0 {
            return Err("query guard drain deadline exceeded");
        }
        Ok(state.snapshot)
    }
}

impl Guard {
    /// A completed operation retires as finished even if Cancel races after
    /// its final delivery. All other paths retire by dropping this guard.
    pub fn finish(mut self) {
        self.finished = true;
    }

    /// Atomically settle the Query runner against a racing Cancel. Call only
    /// after ordinary Runtime drop. A prior Cancel retires this guard as
    /// canceled; otherwise it retires as finished and closes late admission.
    pub fn finish_unless_canceled(mut self) -> bool {
        let mut state = self.cancellation.state();
        let canceled = state.snapshot.cancellation_requested;
        let counts = counts_mut(&mut state.snapshot, self.kind);
        counts.active -= 1;
        if canceled {
            counts.canceled += 1;
        } else {
            counts.finished += 1;
        }
        self.retired = true;
        self.cancellation.0.changed.notify_all();
        canceled
    }

    /// Optional deterministic probe, called inside an admitted blocking read.
    /// The source chooses when to invoke it, for example only after a previous
    /// transport chunk has actually delivered bytes. It never invents I/O.
    /// A timeout is a failed probe; callers must not label it cancellation.
    pub fn hold_if_armed(&self, timeout: Duration) -> Result<(), &'static str> {
        if !matches!(self.kind, Kind::Read) {
            return Err("only a source read can enter the probe hold");
        }
        let mut state = self.cancellation.state();
        if state.read_admission_stopped {
            return Err("query read admission stopped");
        }
        if !state.hold_one_read {
            return Ok(());
        }
        state.hold_one_read = false;
        state.snapshot.held_reads += 1;
        self.cancellation.0.changed.notify_all();
        let started = Instant::now();
        while !state.read_admission_stopped {
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                state.snapshot.held_reads -= 1;
                self.cancellation.0.changed.notify_all();
                return Err("query read probe deadline exceeded");
            }
            (state, _) = self
                .cancellation
                .0
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner());
        }
        state.snapshot.held_reads -= 1;
        self.cancellation.0.changed.notify_all();
        Err(if state.snapshot.cancellation_requested {
            "query canceled"
        } else {
            "query read admission stopped"
        })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.retired {
            return;
        }
        let mut state = self.cancellation.state();
        let counts = counts_mut(&mut state.snapshot, self.kind);
        counts.active -= 1;
        if self.finished {
            counts.finished += 1;
        } else {
            counts.canceled += 1;
        }
        self.cancellation.0.changed.notify_all();
    }
}

fn counts_mut(snapshot: &mut Snapshot, kind: Kind) -> &mut Counts {
    match kind {
        Kind::Work => &mut snapshot.work,
        Kind::Read => &mut snapshot.reads,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_retirement_rejects_late_cancel() {
        let token = Cancellation::new(false);
        let runner = token.admit_work().unwrap();
        token.admit_read().unwrap().finish();
        assert!(!runner.finish_unless_canceled());
        let late = token.cancel();
        assert!(!late.cancellation_requested);
        assert_eq!(late.work.finished, 1);
        assert_eq!(late.work.canceled, 0);
        assert_eq!(late.reads.finished, 1);
        token.wait_drained(Duration::ZERO).unwrap();
    }

    #[test]
    fn accepted_cancel_owns_retirement_and_closes_read_admission() {
        let token = Cancellation::new(false);
        let runner = token.admit_work().unwrap();
        let read = token.admit_read().unwrap();
        let accepted = token.cancel();
        assert!(accepted.cancellation_requested);
        assert_eq!(accepted.work.active, 1);
        assert_eq!(accepted.reads.active, 1);
        assert!(token.admit_read().is_err());
        drop(read);
        assert!(runner.finish_unless_canceled());
        let terminal = token.wait_drained(Duration::ZERO).unwrap();
        assert_eq!(terminal.work.canceled, 1);
        assert_eq!(terminal.reads.canceled, 1);
        assert_eq!(terminal.reads.rejected, 1);
    }

    #[test]
    fn failure_drain_keeps_explicit_cancel_admissible() {
        let token = Cancellation::new(false);
        let runner = token.admit_work().unwrap();
        token.stop_reads();
        assert!(!token.snapshot().cancellation_requested);
        assert!(token.admit_read().is_err());
        let accepted = token.cancel();
        assert!(accepted.cancellation_requested);
        assert_eq!(accepted.work.active, 1);
        assert!(runner.finish_unless_canceled());
        assert_eq!(token.wait_drained(Duration::ZERO).unwrap().work.canceled, 1);
    }

    #[test]
    fn failure_drain_releases_hold_without_inventing_host_cancel() {
        let token = Cancellation::new(true);
        let runner = token.admit_work().unwrap();
        let reader_token = token.clone();
        let reader = std::thread::spawn(move || {
            let read = reader_token.admit_read().unwrap();
            read.hold_if_armed(Duration::from_secs(2))
        });
        let (state, _) = token
            .0
            .changed
            .wait_timeout_while(token.state(), Duration::from_secs(2), |state| {
                state.snapshot.held_reads == 0
            })
            .unwrap();
        assert_eq!(state.snapshot.held_reads, 1);
        drop(state);
        token.stop_reads();
        assert_eq!(reader.join().unwrap(), Err("query read admission stopped"));
        assert!(!runner.finish_unless_canceled());
        let terminal = token.wait_drained(Duration::ZERO).unwrap();
        assert!(!terminal.cancellation_requested);
        assert_eq!(terminal.held_reads, 0);
        assert_eq!(terminal.work.finished, 1);
        assert_eq!(terminal.reads.canceled, 1);
        assert!(!token.cancel().cancellation_requested);
    }
}
