//! Payment owners for SFTP work (contract `RetainedOwnership`).
//!
//! Counters here are reports of owners that actually exist, never a timer:
//! a connection permit is live until its owner drops; a batch's bytes are
//! live until the core drops the batch; work that may outlive the
//! operation's future (the russh session task with its socket, a blocking
//! name lookup) reports live until that work itself drops its [`ExitGuard`],
//! and owners parked on it are released only then.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{Notify, OwnedSemaphorePermit};

use super::super::super::contract::{LiveResources, RetainedOwnership};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn add_live(left: LiveResources, right: LiveResources) -> LiveResources {
    LiveResources {
        bytes: left.bytes.saturating_add(right.bytes),
        file_descriptors: left.file_descriptors.saturating_add(right.file_descriptors),
        sockets: left.sockets.saturating_add(right.sockets),
        tasks: left.tasks.saturating_add(right.tasks),
        permits: left.permits.saturating_add(right.permits),
    }
}

/// One reserved connection slot of this Driver (prepare → finish).
pub(super) struct ConnectionReservation {
    _permit: OwnedSemaphorePermit,
}

impl ConnectionReservation {
    pub(super) fn new(permit: OwnedSemaphorePermit) -> Self {
        Self { _permit: permit }
    }
}

impl RetainedOwnership for ConnectionReservation {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            permits: 1,
            ..LiveResources::default()
        }
    }
}

/// Bytes an operation still retains in batches the core owns.
#[derive(Default)]
pub(super) struct RetainedBytes(AtomicU64);

impl RetainedBytes {
    pub(super) fn get(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Paid with a delivered NativeBatch: dropping the batch is the release.
pub(super) struct BatchPayment {
    bytes: u64,
    account: Arc<RetainedBytes>,
}

impl BatchPayment {
    pub(super) fn new(bytes: u64, account: Arc<RetainedBytes>) -> Self {
        account.0.fetch_add(bytes, Ordering::SeqCst);
        Self { bytes, account }
    }
}

impl Drop for BatchPayment {
    fn drop(&mut self) {
        self.account.0.fetch_sub(self.bytes, Ordering::SeqCst);
    }
}

impl RetainedOwnership for BatchPayment {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.bytes,
            ..LiveResources::default()
        }
    }
}

struct ExitState {
    /// What the running work holds until it exits.
    running: LiveResources,
    exited: AtomicBool,
    parked: Mutex<Vec<Box<dyn RetainedOwnership>>>,
    notify: Notify,
}

/// Held by the work itself (moved into the session task's stream or the
/// blocking lookup); dropping it is the actual exit.
pub(crate) struct ExitGuard(Arc<ExitState>);

/// Observes one piece of work that may outlive the operation future.
#[derive(Clone)]
pub(crate) struct ExitWatch(Arc<ExitState>);

pub(super) fn exit_pair(running: LiveResources) -> (ExitWatch, ExitGuard) {
    let state = Arc::new(ExitState {
        running,
        exited: AtomicBool::new(false),
        parked: Mutex::new(Vec::new()),
        notify: Notify::new(),
    });
    (ExitWatch(Arc::clone(&state)), ExitGuard(state))
}

impl Drop for ExitGuard {
    fn drop(&mut self) {
        // Mark exit under the lock so `park` can never add an owner after
        // the parked owners were released.
        let parked = {
            let mut parked = lock(&self.0.parked);
            self.0.exited.store(true, Ordering::SeqCst);
            std::mem::take(&mut *parked)
        };
        drop(parked);
        self.0.notify.notify_waiters();
    }
}

impl ExitWatch {
    pub(super) fn exited(&self) -> bool {
        self.0.exited.load(Ordering::SeqCst)
    }

    pub(super) async fn wait(&self) {
        loop {
            let notified = self.0.notify.notified();
            let mut notified = std::pin::pin!(notified);
            notified.as_mut().enable();
            if self.exited() {
                return;
            }
            notified.await;
        }
    }

    /// Keep `owner` paid until this work exits; release it at once if the
    /// work already has.
    pub(super) fn park(&self, owner: Box<dyn RetainedOwnership>) {
        let mut parked = lock(&self.0.parked);
        if self.exited() {
            drop(parked);
            drop(owner);
        } else {
            parked.push(owner);
        }
    }

    pub(super) fn live(&self) -> LiveResources {
        let parked = lock(&self.0.parked);
        let mut live = parked.iter().fold(LiveResources::default(), |sum, owner| {
            add_live(sum, owner.live_resources())
        });
        if !self.exited() {
            live = add_live(live, self.0.running);
        }
        live
    }
}

/// Keep `owner` paid until every one of `watches` has exited: it is parked on
/// the first, and each exit in turn hands it on to the next (a [`Relay`]), so
/// it is reported exactly once at any time and released only by the last
/// exit. With no watch it is released at once.
pub(super) fn park_until_all_exit(watches: &[ExitWatch], owner: Box<dyn RetainedOwnership>) {
    let mut owner = owner;
    for next in watches.iter().skip(1).rev() {
        owner = Box::new(Relay {
            next: next.clone(),
            owner: Some(owner),
        });
    }
    match watches.first() {
        Some(first) => first.park(owner),
        None => drop(owner),
    }
}

/// An owner parked on one piece of work that, when that work exits and drops
/// its parked owners, parks itself on the next instead of releasing.
struct Relay {
    next: ExitWatch,
    owner: Option<Box<dyn RetainedOwnership>>,
}

impl RetainedOwnership for Relay {
    fn live_resources(&self) -> LiveResources {
        self.owner
            .as_ref()
            .map_or(LiveResources::default(), |owner| owner.live_resources())
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            self.next.park(owner);
        }
    }
}

/// What an unsettled operation still owns after its cleanup allowance or
/// deadline ran out: work that has not exited (with the owners parked on it)
/// and anything else not yet released. Its report reaches zero only through
/// actual exits.
pub(super) struct OperationRemainder {
    watches: Vec<ExitWatch>,
    owners: Vec<Box<dyn RetainedOwnership>>,
}

impl OperationRemainder {
    pub(super) fn new(watches: Vec<ExitWatch>, owners: Vec<Box<dyn RetainedOwnership>>) -> Self {
        Self { watches, owners }
    }
}

impl RetainedOwnership for OperationRemainder {
    fn live_resources(&self) -> LiveResources {
        let watched = self
            .watches
            .iter()
            .fold(LiveResources::default(), |sum, watch| {
                add_live(sum, watch.live())
            });
        self.owners
            .iter()
            .fold(watched, |sum, owner| add_live(sum, owner.live_resources()))
    }
}

/// Two owners that must stay paid together (an authority's remainder and
/// the Driver's own); neither is dropped to make room for the other.
pub(super) struct JointOwnership(
    pub Box<dyn RetainedOwnership>,
    pub Box<dyn RetainedOwnership>,
);

impl RetainedOwnership for JointOwnership {
    fn live_resources(&self) -> LiveResources {
        add_live(self.0.live_resources(), self.1.live_resources())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Probe(Arc<AtomicUsize>);

    impl RetainedOwnership for Probe {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                permits: 1,
                ..LiveResources::default()
            }
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn parked_owners_stay_paid_until_the_work_itself_exits() {
        let drops = Arc::new(AtomicUsize::new(0));
        let running = LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        };
        let (watch, guard) = exit_pair(running);
        watch.park(Box::new(Probe(Arc::clone(&drops))));
        let remainder = OperationRemainder::new(vec![watch.clone()], Vec::new());
        assert_eq!(
            remainder.live_resources(),
            LiveResources {
                sockets: 1,
                tasks: 1,
                permits: 1,
                ..LiveResources::default()
            }
        );
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        let waiter = tokio::spawn({
            let watch = watch.clone();
            async move { watch.wait().await }
        });
        drop(guard);
        waiter.await.unwrap();
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(remainder.live_resources(), LiveResources::default());
        // Parking after the exit releases at once.
        watch.park(Box::new(Probe(Arc::clone(&drops))));
        assert_eq!(drops.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn an_owner_parked_on_several_works_waits_for_the_last_exit() {
        let drops = Arc::new(AtomicUsize::new(0));
        let running = LiveResources {
            tasks: 1,
            ..LiveResources::default()
        };
        let (first, first_guard) = exit_pair(running);
        let (second, second_guard) = exit_pair(running);
        let (third, third_guard) = exit_pair(running);
        let watches = vec![first, second, third];
        park_until_all_exit(&watches, Box::new(Probe(Arc::clone(&drops))));
        let remainder = OperationRemainder::new(watches, Vec::new());
        let permits = |remainder: &OperationRemainder| remainder.live_resources().permits;
        assert_eq!(permits(&remainder), 1, "reported once");
        // Exits in any order: the owner moves on and stays reported once.
        drop(second_guard);
        assert_eq!((permits(&remainder), drops.load(Ordering::SeqCst)), (1, 0));
        drop(first_guard);
        assert_eq!((permits(&remainder), drops.load(Ordering::SeqCst)), (1, 0));
        assert_eq!(remainder.live_resources().tasks, 1, "the third still runs");
        drop(third_guard);
        assert_eq!(drops.load(Ordering::SeqCst), 1, "released by the last exit");
        assert_eq!(remainder.live_resources(), LiveResources::default());
        // No unexited work: released at once.
        park_until_all_exit(&[], Box::new(Probe(Arc::clone(&drops))));
        assert_eq!(drops.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn batch_payments_release_on_drop_only() {
        let account = Arc::new(RetainedBytes::default());
        let first = BatchPayment::new(100, Arc::clone(&account));
        let second = BatchPayment::new(28, Arc::clone(&account));
        assert_eq!(account.get(), 128);
        assert_eq!(first.live_resources().bytes, 100);
        drop(first);
        assert_eq!(account.get(), 28);
        drop(second);
        assert_eq!(account.get(), 0);
    }
}
