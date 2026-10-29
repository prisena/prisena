//! One simulated world: clock, ledger, credentials, injector and authority.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::workspace_browser::contract::{
    DirectoryBindingEpoch, NativeOwner, OperationId, OwnerDocumentEpoch, OwnerId, PassId, Tick,
};

use super::authority::{SimAuthority, SimCredentials};
use super::clock::SimClock;
use super::inject::Injector;
use super::ledger::{SimLedger, lock};
use super::rng::{SimRng, splitmix64};

/// The clock starts well above zero so "before" arithmetic in tests never
/// underflows; the value has no other meaning.
pub(crate) const SIM_EPOCH: Tick = Tick(1_000_000);

struct EnvInner {
    seed: u64,
    clock: SimClock,
    ledger: SimLedger,
    credentials: SimCredentials,
    injector: Injector,
    authority: Arc<SimAuthority>,
    last_directory_epoch: Mutex<u64>,
    operations: AtomicU64,
    passes: AtomicU64,
}

/// Shared simulation environment; clones share one world. Several fake
/// Drivers (one per namespace) and the browser under test use the same env,
/// so one clock and one account cover all of them.
#[derive(Clone)]
pub(crate) struct SimEnv {
    inner: Arc<EnvInner>,
}

impl SimEnv {
    pub(crate) fn new(seed: u64) -> Self {
        let clock = SimClock::starting_at(SIM_EPOCH);
        let credentials = SimCredentials::default();
        let authority = Arc::new(SimAuthority::new(&clock, &credentials));
        Self {
            inner: Arc::new(EnvInner {
                seed,
                injector: Injector::new(&clock, seed),
                clock,
                ledger: SimLedger::default(),
                credentials,
                authority,
                last_directory_epoch: Mutex::new(0),
                operations: AtomicU64::new(0),
                passes: AtomicU64::new(0),
            }),
        }
    }

    pub(crate) fn seed(&self) -> u64 {
        self.inner.seed
    }

    pub(crate) fn clock(&self) -> &SimClock {
        &self.inner.clock
    }

    pub(crate) fn ledger(&self) -> &SimLedger {
        &self.inner.ledger
    }

    pub(crate) fn credentials(&self) -> &SimCredentials {
        &self.inner.credentials
    }

    pub(crate) fn injector(&self) -> &Injector {
        &self.inner.injector
    }

    pub(crate) fn authority(&self) -> Arc<SimAuthority> {
        Arc::clone(&self.inner.authority)
    }

    /// An independent seeded stream for one consumer (`stream` names it).
    pub(crate) fn rng(&self, stream: u64) -> SimRng {
        let mut state = self.inner.seed ^ stream.rotate_left(17);
        SimRng::seeded(splitmix64(&mut state))
    }

    /// Process-global style allocation: strictly increasing, never reused.
    pub(crate) fn next_directory_epoch(&self) -> DirectoryBindingEpoch {
        let mut last = lock(&self.inner.last_directory_epoch);
        let epoch =
            DirectoryBindingEpoch::after(*last).expect("simulated epochs stay below the cap");
        *last = epoch.get();
        epoch
    }

    pub(crate) fn next_operation(&self) -> OperationId {
        OperationId(self.inner.operations.fetch_add(1, Ordering::SeqCst) + 1)
    }

    pub(crate) fn next_pass(&self) -> PassId {
        PassId(self.inner.passes.fetch_add(1, Ordering::SeqCst) + 1)
    }
}

/// A native owner as the Host would derive it from the calling Window/document.
pub(crate) fn sim_owner(window: u64, document: u64) -> NativeOwner {
    NativeOwner {
        window: OwnerId(window),
        document: OwnerDocumentEpoch(document),
    }
}
