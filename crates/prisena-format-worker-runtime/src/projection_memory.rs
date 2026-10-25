//! Source-free memory leases for actual retained-projection callbacks.
//! Framework setup/bookkeeping is separate from the native allocations which
//! must obtain their own original prior lease. No Query/Job/source is lent.
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionMemoryError {
    Capacity,
    Closed,
    Canceled,
    Shutdown,
    Foreign,
    Invariant,
}
impl fmt::Display for ProjectionMemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Capacity => "retained projection memory capacity is full",
            Self::Closed => "retained projection callback is closed",
            Self::Canceled => "retained projection call was canceled",
            Self::Shutdown => "retained projection Worker is shutting down",
            Self::Foreign => "retained projection permit belongs to another operation",
            Self::Invariant => "retained projection memory accounting fault",
        })
    }
}
impl std::error::Error for ProjectionMemoryError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProjectionMemoryUsage {
    pub reserved: u64,
    pub peak: u64,
    pub operations: usize,
    pub leases: u64,
    pub closing: bool,
    pub fault: bool,
}
struct Operation {
    open: bool,
    reserved: u64,
    leases: u64,
}
struct State {
    next: u64,
    reserved: u64,
    peak: u64,
    leases: u64,
    closing: bool,
    fault: bool,
    operations: BTreeMap<u64, Operation>,
}
pub(crate) struct ProjectionMemoryLedger {
    state: Mutex<State>,
    limit: u64,
    max_operations: usize,
    shutdown: CancellationToken,
    changed: Arc<Notify>,
}
impl ProjectionMemoryLedger {
    pub(crate) fn new(
        limit: u64,
        max_operations: usize,
        shutdown: CancellationToken,
        changed: Arc<Notify>,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                next: 1,
                reserved: 0,
                peak: 0,
                leases: 0,
                closing: false,
                fault: false,
                operations: BTreeMap::new(),
            }),
            limit,
            max_operations,
            shutdown,
            changed,
        })
    }
    fn update<T>(
        &self,
        action: impl FnOnce(&mut State) -> Result<T, ProjectionMemoryError>,
    ) -> Result<T, ProjectionMemoryError> {
        let (result, became_faulted) = {
            let (mut state, poisoned) = match self.state.lock() {
                Ok(state) => (state, false),
                Err(poisoned) => (poisoned.into_inner(), true),
            };
            // Observe BEFORE marking a first Mutex poison. Read-only calls to
            // an already faulted account must not wake their own drain waiter.
            let was_faulted = state.fault;
            state.fault |= poisoned;
            let result = action(&mut state);
            if matches!(result, Err(ProjectionMemoryError::Invariant)) {
                state.fault = true;
            }
            (result, !was_faulted && state.fault)
        };
        if became_faulted {
            self.shutdown.cancel();
            self.changed.notify_waiters();
        }
        result
    }
    pub(crate) fn open(
        self: &Arc<Self>,
        cancellation: CancellationToken,
    ) -> Result<ProjectionMemoryOwner, ProjectionMemoryError> {
        let operation = self.update(|state| {
            if state.fault {
                return Err(ProjectionMemoryError::Invariant);
            }
            if state.closing || self.shutdown.is_cancelled() {
                return Err(ProjectionMemoryError::Shutdown);
            }
            if cancellation.is_cancelled() {
                return Err(ProjectionMemoryError::Canceled);
            }
            if state.operations.len() >= self.max_operations {
                return Err(ProjectionMemoryError::Capacity);
            }
            let operation = state.next;
            let next = operation
                .checked_add(1)
                .ok_or(ProjectionMemoryError::Invariant)?;
            state.operations.insert(
                operation,
                Operation {
                    open: true,
                    reserved: 0,
                    leases: 0,
                },
            );
            state.next = next;
            Ok(operation)
        })?;
        Ok(ProjectionMemoryOwner {
            context: RetainedProjectionContext {
                ledger: self.clone(),
                operation,
                cancellation,
            },
        })
    }
    pub(crate) fn stop(&self) {
        let _ = self.update(|state| {
            state.closing = true;
            Ok(())
        });
        self.changed.notify_waiters();
    }
    pub(crate) fn usage(&self) -> ProjectionMemoryUsage {
        // Read through the same poison/fault path, without a new allocation.
        self.update(|state| {
            Ok(ProjectionMemoryUsage {
                reserved: state.reserved,
                peak: state.peak,
                operations: state.operations.len(),
                leases: state.leases,
                closing: state.closing,
                fault: state.fault,
            })
        })
        .expect("usage observation returns no accounting error")
    }
    fn close(&self, operation: u64) {
        let _ = self.update(|state| {
            let current = state
                .operations
                .get_mut(&operation)
                .ok_or(ProjectionMemoryError::Invariant)?;
            if !current.open {
                return Err(ProjectionMemoryError::Invariant);
            }
            if current.leases == 0 && current.reserved != 0 {
                return Err(ProjectionMemoryError::Invariant);
            }
            current.open = false;
            if current.leases == 0 {
                state.operations.remove(&operation);
            }
            Ok(())
        });
        self.changed.notify_waiters();
    }
    fn release(&self, operation: u64, bytes: u64) {
        // Releasing an original lease remains valid after stop/close/fault.
        // Compute every subtraction before committing any counter mutation.
        let _ = self.update(|state| {
            let current = state
                .operations
                .get_mut(&operation)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let reserved = current
                .reserved
                .checked_sub(bytes)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let leases = current
                .leases
                .checked_sub(1)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_sub(bytes)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let lease_total = state
                .leases
                .checked_sub(1)
                .ok_or(ProjectionMemoryError::Invariant)?;
            if !current.open && leases == 0 && reserved != 0 {
                return Err(ProjectionMemoryError::Invariant);
            }
            current.reserved = reserved;
            current.leases = leases;
            state.reserved = total;
            state.leases = lease_total;
            if !current.open && leases == 0 {
                state.operations.remove(&operation);
            }
            Ok(())
        });
        self.changed.notify_waiters();
    }
}

/// Only the actual runtime callback owns this non-clone close capability.
pub(crate) struct ProjectionMemoryOwner {
    context: RetainedProjectionContext,
}
impl ProjectionMemoryOwner {
    pub(crate) fn context(&self) -> RetainedProjectionContext {
        self.context.clone()
    }
}
impl Drop for ProjectionMemoryOwner {
    fn drop(&mut self) {
        self.context.ledger.close(self.context.operation);
    }
}

/// One real source-free operation. Cannot be minted by a native adapter.
/// Clones grant no extra allowance. Callback return, call cancellation and
/// shutdown forbid growth; original leases remain charged until their Drop.
#[derive(Clone)]
pub struct RetainedProjectionContext {
    ledger: Arc<ProjectionMemoryLedger>,
    operation: u64,
    cancellation: CancellationToken,
}
impl RetainedProjectionContext {
    pub fn checkpoint(&self) -> Result<(), ProjectionMemoryError> {
        self.ledger.update(|state| {
            if state.fault {
                return Err(ProjectionMemoryError::Invariant);
            }
            if state.closing || self.ledger.shutdown.is_cancelled() {
                return Err(ProjectionMemoryError::Shutdown);
            }
            if self.cancellation.is_cancelled() {
                return Err(ProjectionMemoryError::Canceled);
            }
            if !state
                .operations
                .get(&self.operation)
                .is_some_and(|operation| operation.open)
            {
                return Err(ProjectionMemoryError::Closed);
            }
            Ok(())
        })
    }
    pub fn reserve(&self, bytes: u64) -> Result<RetainedProjectionPermit, ProjectionMemoryError> {
        self.ledger.update(|state| {
            if state.fault {
                return Err(ProjectionMemoryError::Invariant);
            }
            if state.closing || self.ledger.shutdown.is_cancelled() {
                return Err(ProjectionMemoryError::Shutdown);
            }
            if self.cancellation.is_cancelled() {
                return Err(ProjectionMemoryError::Canceled);
            }
            let current = state
                .operations
                .get_mut(&self.operation)
                .filter(|operation| operation.open)
                .ok_or(ProjectionMemoryError::Closed)?;
            if bytes > self.ledger.limit.saturating_sub(state.reserved) {
                return Err(ProjectionMemoryError::Capacity);
            }
            let reserved = current
                .reserved
                .checked_add(bytes)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let leases = current
                .leases
                .checked_add(1)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_add(bytes)
                .ok_or(ProjectionMemoryError::Invariant)?;
            let lease_total = state
                .leases
                .checked_add(1)
                .ok_or(ProjectionMemoryError::Invariant)?;
            if total > self.ledger.limit {
                return Err(ProjectionMemoryError::Capacity);
            }
            current.reserved = reserved;
            current.leases = leases;
            state.reserved = total;
            state.leases = lease_total;
            state.peak = state.peak.max(total);
            Ok(())
        })?;
        Ok(RetainedProjectionPermit {
            context: self.clone(),
            bytes,
        })
    }
    pub fn validate_permit(
        &self,
        permit: &RetainedProjectionPermit,
    ) -> Result<(), ProjectionMemoryError> {
        if !Arc::ptr_eq(&self.ledger, &permit.context.ledger)
            || self.operation != permit.context.operation
        {
            return Err(ProjectionMemoryError::Foreign);
        }
        self.checkpoint()
    }
    pub fn limit_bytes(&self) -> u64 {
        self.ledger.limit
    }
}

/// Original prior payment. Non-cloneable and inseparable from its operation.
/// Zero-byte permits still retain the operation's outstanding-owner slot.
/// A native model/error/encoded/control owner must keep this through last Drop.
#[must_use = "keep the original projection permit through the funded value's last Drop"]
pub struct RetainedProjectionPermit {
    context: RetainedProjectionContext,
    bytes: u64,
}
impl RetainedProjectionPermit {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
impl Drop for RetainedProjectionPermit {
    fn drop(&mut self) {
        self.context
            .ledger
            .release(self.context.operation, self.bytes);
    }
}

#[cfg(test)]
mod tests;
