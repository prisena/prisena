//! Payment owners for simulated resources and the account they report to.
//!
//! Contract owners (`NativeBatch.ownership`, `Prepared.reservations`,
//! `Settlement.remaining`, `PreparationFailure.retained`) are `SimOwnership`
//! values. Each owner has two parts: *idle* resources (buffers, an idle
//! permit) are released by dropping the owner, which is the actual release
//! for idle values; *working* resources belong to a simulated task (a stuck
//! CLOSE, an unjoined KDC exchange) and are released only when that task
//! exits. Dropping an owner whose task still runs is recorded as a violation
//! and its working resources stay counted: that is the "premature
//! account-zero" B12 forbids, made visible instead of silently zeroed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::workspace_browser::contract::{LiveResources, OperationId, RetainedOwnership};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn add_resources(left: LiveResources, right: LiveResources) -> LiveResources {
    LiveResources {
        bytes: left.bytes.saturating_add(right.bytes),
        file_descriptors: left.file_descriptors.saturating_add(right.file_descriptors),
        sockets: left.sockets.saturating_add(right.sockets),
        tasks: left.tasks.saturating_add(right.tasks),
        permits: left.permits.saturating_add(right.permits),
    }
}

pub(crate) fn sub_resources(left: LiveResources, right: LiveResources) -> LiveResources {
    LiveResources {
        bytes: left.bytes.saturating_sub(right.bytes),
        file_descriptors: left.file_descriptors.saturating_sub(right.file_descriptors),
        sockets: left.sockets.saturating_sub(right.sockets),
        tasks: left.tasks.saturating_sub(right.tasks),
        permits: left.permits.saturating_sub(right.permits),
    }
}

fn max_resources(left: LiveResources, right: LiveResources) -> LiveResources {
    LiveResources {
        bytes: left.bytes.max(right.bytes),
        file_descriptors: left.file_descriptors.max(right.file_descriptors),
        sockets: left.sockets.max(right.sockets),
        tasks: left.tasks.max(right.tasks),
        permits: left.permits.max(right.permits),
    }
}

pub(crate) fn is_zero(resources: LiveResources) -> bool {
    resources == LiveResources::default()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LedgerViolation {
    /// The owner value was dropped while its task still held working resources.
    DroppedBeforeTaskExit {
        label: &'static str,
        operation: Option<OperationId>,
        working: LiveResources,
    },
}

/// One still-accounted owner, for assertions and diagnostics.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OwnerSummary {
    pub id: u64,
    pub label: &'static str,
    pub operation: Option<OperationId>,
    pub live: LiveResources,
    pub owner_dropped: bool,
    pub task_running: bool,
}

#[derive(Debug)]
struct OwnerRecord {
    label: &'static str,
    operation: Option<OperationId>,
    idle: LiveResources,
    working: LiveResources,
    task_running: bool,
    owner_dropped: bool,
}

impl OwnerRecord {
    fn live(&self) -> LiveResources {
        let idle = if self.owner_dropped {
            LiveResources::default()
        } else {
            self.idle
        };
        if self.task_running {
            add_resources(idle, self.working)
        } else {
            idle
        }
    }
}

#[derive(Debug, Default)]
struct LedgerState {
    next_id: u64,
    owners: BTreeMap<u64, OwnerRecord>,
    live: LiveResources,
    peak: LiveResources,
    violations: Vec<LedgerViolation>,
}

/// The simulated payment account. Clones share it.
#[derive(Clone, Debug, Default)]
pub(crate) struct SimLedger {
    state: Arc<Mutex<LedgerState>>,
}

impl SimLedger {
    /// An owner whose resources are all idle: dropping it releases them.
    pub(crate) fn own(
        &self,
        label: &'static str,
        operation: Option<OperationId>,
        idle: LiveResources,
    ) -> SimOwnership {
        self.own_work(label, operation, idle, LiveResources::default())
            .0
    }

    /// An owner plus the task holding its working resources.
    pub(crate) fn own_work(
        &self,
        label: &'static str,
        operation: Option<OperationId>,
        idle: LiveResources,
        working: LiveResources,
    ) -> (SimOwnership, SimTask) {
        let mut state = lock(&self.state);
        state.next_id += 1;
        let id = state.next_id;
        state.owners.insert(
            id,
            OwnerRecord {
                label,
                operation,
                idle,
                working,
                task_running: !is_zero(working),
                owner_dropped: false,
            },
        );
        state.live = add_resources(state.live, add_resources(idle, working));
        state.peak = max_resources(state.peak, state.live);
        drop(state);
        (
            SimOwnership {
                id,
                ledger: self.clone(),
            },
            SimTask {
                id,
                ledger: self.clone(),
            },
        )
    }

    fn owner_live(&self, id: u64) -> LiveResources {
        lock(&self.state)
            .owners
            .get(&id)
            .map_or_else(LiveResources::default, OwnerRecord::live)
    }

    fn drop_owner(&self, id: u64) {
        let mut state = lock(&self.state);
        let Some(record) = state.owners.get_mut(&id) else {
            return;
        };
        record.owner_dropped = true;
        let released = record.idle;
        let violation = record
            .task_running
            .then_some(LedgerViolation::DroppedBeforeTaskExit {
                label: record.label,
                operation: record.operation,
                working: record.working,
            });
        let finished = !record.task_running;
        if finished {
            state.owners.remove(&id);
        }
        state.live = sub_resources(state.live, released);
        state.violations.extend(violation);
    }

    fn exit_task(&self, id: u64) {
        let mut state = lock(&self.state);
        let Some(record) = state.owners.get_mut(&id) else {
            return;
        };
        if !record.task_running {
            return;
        }
        record.task_running = false;
        let released = record.working;
        if record.owner_dropped {
            state.owners.remove(&id);
        }
        state.live = sub_resources(state.live, released);
    }

    /// Total resources currently paid for, including tasks that have not exited.
    pub(crate) fn live(&self) -> LiveResources {
        lock(&self.state).live
    }

    pub(crate) fn peak(&self) -> LiveResources {
        lock(&self.state).peak
    }

    pub(crate) fn violations(&self) -> Vec<LedgerViolation> {
        lock(&self.state).violations.clone()
    }

    pub(crate) fn owners(&self) -> Vec<OwnerSummary> {
        lock(&self.state)
            .owners
            .iter()
            .map(|(id, record)| OwnerSummary {
                id: *id,
                label: record.label,
                operation: record.operation,
                live: record.live(),
                owner_dropped: record.owner_dropped,
                task_running: record.task_running,
            })
            .collect()
    }

    /// Live resources still attributed to one operation.
    pub(crate) fn live_for(&self, operation: OperationId) -> LiveResources {
        self.owners()
            .into_iter()
            .filter(|owner| owner.operation == Some(operation))
            .fold(LiveResources::default(), |total, owner| {
                add_resources(total, owner.live)
            })
    }
}

/// A payment owner handed across the contract. Not Clone: one owner, one release.
#[derive(Debug)]
pub(crate) struct SimOwnership {
    id: u64,
    ledger: SimLedger,
}

impl SimOwnership {
    #[allow(dead_code, reason = "Ownership correlation diagnostic")]
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

impl RetainedOwnership for SimOwnership {
    fn live_resources(&self) -> LiveResources {
        self.ledger.owner_live(self.id)
    }
}

impl Drop for SimOwnership {
    fn drop(&mut self) {
        self.ledger.drop_owner(self.id);
    }
}

/// The simulated task side of an owner's working resources. Dropping it is
/// the task's exit; keep it alive to model work that has not stopped.
#[derive(Debug)]
pub(crate) struct SimTask {
    id: u64,
    ledger: SimLedger,
}

impl SimTask {
    #[allow(dead_code, reason = "Ownership correlation diagnostic")]
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn exit(self) {}
}

impl Drop for SimTask {
    fn drop(&mut self) {
        self.ledger.exit_task(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(bytes: u64) -> LiveResources {
        LiveResources {
            bytes,
            ..LiveResources::default()
        }
    }

    #[test]
    fn idle_owners_release_on_drop_and_tasks_on_exit() {
        let ledger = SimLedger::default();
        let idle = ledger.own("buffer", None, bytes(10));
        assert_eq!(idle.live_resources(), bytes(10));
        let (owner, task) = ledger.own_work("close", Some(OperationId(1)), bytes(1), bytes(5));
        assert_eq!(ledger.live(), bytes(16));
        drop(idle);
        assert_eq!(ledger.live(), bytes(6));
        task.exit();
        assert_eq!(owner.live_resources(), bytes(1));
        drop(owner);
        assert!(is_zero(ledger.live()));
        assert_eq!(ledger.peak(), bytes(16));
        assert!(ledger.violations().is_empty());
        assert!(ledger.owners().is_empty());
    }

    #[test]
    fn dropping_an_owner_before_its_task_exits_is_visible_and_still_paid() {
        let ledger = SimLedger::default();
        let (owner, task) = ledger.own_work("stuck", Some(OperationId(2)), bytes(0), bytes(7));
        drop(owner);
        assert_eq!(ledger.live(), bytes(7));
        assert_eq!(ledger.live_for(OperationId(2)), bytes(7));
        assert!(matches!(
            ledger.violations().as_slice(),
            [LedgerViolation::DroppedBeforeTaskExit { label: "stuck", .. }]
        ));
        drop(task);
        assert!(is_zero(ledger.live()));
        assert!(ledger.owners().is_empty());
    }
}
