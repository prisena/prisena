//! Source-free memory leases for actual projection, Open and local LiveRead results.
//! Ordinary framework setup/bookkeeping retains its existing path. Native
//! retained-current entries debit their actual Box before construction in this
//! SAME ledger; every value obtains its own original prior lease. No
//! Query/Job/source or second current issuer is lent.
mod future_scope;
pub use future_scope::{RetainedProjectionFutureLoan, RetainedProjectionFutureScope};
mod native_current;
mod owned_projection;
pub(crate) use owned_projection::ProjectionOwned;
pub use owned_projection::ProjectionPayloadRefused;
mod open_response;
#[cfg(test)]
pub(crate) use open_response::test_original_response;
pub use open_response::{OpenResponseError, OpenResponseRefused, OpenResponseRetirement};
mod live_read_result;
pub use live_read_result::{
    LiveReadMintRefused, LiveReadResultPermit, LiveReadResultReceiver, LiveReadResultWriter,
    LiveReadWriterRefused,
};
pub(crate) use live_read_result::{LiveReadResultMemoryOwner, LiveReadResultPayload};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PayloadMemoryError {
    Capacity,
    Closed,
    Canceled,
    Shutdown,
    Foreign,
    Invariant,
}
impl fmt::Display for PayloadMemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Capacity => "native payload memory capacity is full",
            Self::Closed => "native payload callback is closed",
            Self::Canceled => "native payload call was canceled",
            Self::Shutdown => "native payload Worker is shutting down",
            Self::Foreign => "native payload permit belongs to another operation",
            Self::Invariant => "native payload memory accounting fault",
        })
    }
}
impl std::error::Error for PayloadMemoryError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PayloadMemoryUsage {
    pub reserved: u64,
    pub peak: u64,
    pub operations: usize,
    pub leases: u64,
    pub closing: bool,
    pub fault: bool,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Projection,
    OpenResult,
    LiveReadResult,
}
struct Operation {
    kind: Kind,
    open: bool,
    reserved: u64,
    leases: u64,
    native: Option<native_current::Limits>,
}
struct State {
    next: u64,
    reserved: u64,
    peak: u64,
    leases: u64,
    closing: bool,
    fault: bool,
    operations: BTreeMap<u64, Operation>,
    native: native_current::Entries,
}
pub(crate) struct PayloadMemoryLedger {
    state: Mutex<State>,
    limit: u64,
    max_operations: usize,
    shutdown: CancellationToken,
    changed: Arc<Notify>,
    #[cfg(test)]
    test_release: Mutex<Option<fn()>>,
    #[cfg(test)]
    test_native_retire: Mutex<Option<fn()>>,
}
impl PayloadMemoryLedger {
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
                native: native_current::Entries::default(),
            }),
            limit,
            max_operations,
            shutdown,
            changed,
            #[cfg(test)]
            test_release: Mutex::new(None),
            #[cfg(test)]
            test_native_retire: Mutex::new(None),
        })
    }
    fn update<T>(
        &self,
        action: impl FnOnce(&mut State) -> Result<T, PayloadMemoryError>,
    ) -> Result<T, PayloadMemoryError> {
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
            if matches!(result, Err(PayloadMemoryError::Invariant)) {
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
    fn open_kind(
        self: &Arc<Self>,
        cancellation: CancellationToken,
        kind: Kind,
        native_limits: Option<(u64, u64)>,
    ) -> Result<PayloadMemoryOwner, PayloadMemoryError> {
        if let Some((live, ipc)) = native_limits {
            if kind != Kind::Projection {
                return Err(PayloadMemoryError::Foreign);
            }
            return self
                .open_native_current(cancellation, live, ipc)
                .map(|owner| owner.inner);
        }
        let operation = self.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if cancellation.is_cancelled() {
                return Err(PayloadMemoryError::Canceled);
            }
            if state.operation_count() >= self.max_operations {
                return Err(PayloadMemoryError::Capacity);
            }
            let operation = state.next;
            let next = operation
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            state.operations.insert(
                operation,
                Operation {
                    kind,
                    open: true,
                    reserved: 0,
                    leases: 0,
                    native: None,
                },
            );
            state.next = next;
            Ok(operation)
        })?;
        Ok(PayloadMemoryOwner {
            context: PayloadOperation {
                ledger: self.clone(),
                operation,
                cancellation,
                kind,
            },
        })
    }
    pub(crate) fn open(
        self: &Arc<Self>,
        cancellation: CancellationToken,
    ) -> Result<ProjectionMemoryOwner, PayloadMemoryError> {
        self.open_kind(cancellation, Kind::Projection, None)
            .map(|inner| ProjectionMemoryOwner { inner })
    }
    pub(crate) fn open_result_receiver(
        self: &Arc<Self>,
        cancellation: CancellationToken,
        origin: Arc<crate::timing::WorkerStageTiming>,
    ) -> Result<(OpenResultMemoryOwner, OpenResultReceiver), PayloadMemoryError> {
        let inner = self.open_kind(cancellation, Kind::OpenResult, None)?;
        let receiver = OpenResultReceiver {
            operation: inner.context.clone(),
            origin,
        };
        Ok((OpenResultMemoryOwner { _inner: inner }, receiver))
    }
    pub(crate) fn live_read_result_receiver(
        self: &Arc<Self>,
        cancellation: CancellationToken,
        origin: Arc<crate::timing::WorkerStageTiming>,
        bounds: crate::AdapterResultPolicy,
    ) -> Result<(LiveReadResultMemoryOwner, LiveReadResultReceiver), PayloadMemoryError> {
        let inner = self.open_kind(cancellation, Kind::LiveReadResult, None)?;
        let receiver = LiveReadResultReceiver {
            operation: inner.context.clone(),
            origin,
            bounds,
        };
        Ok((LiveReadResultMemoryOwner { _inner: inner }, receiver))
    }
    pub(crate) fn stop(&self) {
        let _ = self.update(|state| {
            state.closing = true;
            Ok(())
        });
        self.changed.notify_waiters();
    }
    pub(crate) fn usage(&self) -> PayloadMemoryUsage {
        // Read through the same poison/fault path, without a new allocation.
        self.update(|state| {
            Ok(PayloadMemoryUsage {
                reserved: state.reserved,
                peak: state.peak,
                operations: state.operation_count(),
                leases: state.leases,
                closing: state.closing,
                fault: state.fault,
            })
        })
        .expect("usage observation returns no accounting error")
    }
    fn close(&self, operation: u64) {
        let retired = self.update(|state| {
            let current = state
                .operation_mut(operation)
                .ok_or(PayloadMemoryError::Invariant)?;
            if !current.open {
                return Err(PayloadMemoryError::Invariant);
            }
            let control = current.native.as_ref().map_or(0, |native| native.control);
            if current.leases == 0 && current.reserved != control {
                return Err(PayloadMemoryError::Invariant);
            }
            current.open = false;
            state.unlink_closed(operation)
        });
        if let Ok(retired) = retired {
            self.retire_detached(retired);
        }
        self.changed.notify_waiters();
    }
    fn release(&self, operation: u64, bytes: u64, ipc_bytes: u64) {
        #[cfg(test)]
        {
            let observe = *self.test_release.lock().unwrap();
            if let Some(observe) = observe
                && let Err(panic) = std::panic::catch_unwind(observe)
            {
                let _ = self.update::<()>(|_| Err(PayloadMemoryError::Invariant));
                std::panic::resume_unwind(panic);
            }
        }
        let retired = self.update(|state| {
            let current = state
                .operation(operation)
                .ok_or(PayloadMemoryError::Invariant)?;
            let reserved = current
                .reserved
                .checked_sub(bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            let leases = current
                .leases
                .checked_sub(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_sub(bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            let lease_total = state
                .leases
                .checked_sub(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let control = current.native.as_ref().map_or(0, |native| native.control);
            let native_ipc = current
                .native
                .as_ref()
                .map(|native| {
                    native
                        .ipc_reserved
                        .checked_sub(ipc_bytes)
                        .ok_or(PayloadMemoryError::Invariant)
                })
                .transpose()?;
            if current.native.is_none() && ipc_bytes != 0 {
                return Err(PayloadMemoryError::Invariant);
            }
            if reserved < control || (!current.open && leases == 0 && reserved != control) {
                return Err(PayloadMemoryError::Invariant);
            }
            let current = state
                .operation_mut(operation)
                .ok_or(PayloadMemoryError::Invariant)?;
            current.reserved = reserved;
            current.leases = leases;
            if let Some(ipc) = native_ipc {
                current
                    .native
                    .as_mut()
                    .ok_or(PayloadMemoryError::Invariant)?
                    .ipc_reserved = ipc;
            }
            state.reserved = total;
            state.leases = lease_total;
            state.unlink_closed(operation)
        });
        if let Ok(retired) = retired {
            self.retire_detached(retired);
        }
        self.changed.notify_waiters();
    }
}

/// Only the actual runtime callback owns this non-clone close capability.
struct PayloadMemoryOwner {
    context: PayloadOperation,
}
impl Drop for PayloadMemoryOwner {
    fn drop(&mut self) {
        self.context.ledger.close(self.context.operation);
    }
}

/// One real source-free operation. Cannot be minted by a native adapter.
/// Clones grant no extra allowance. Callback return, call cancellation and
/// shutdown forbid growth; original leases remain charged until their Drop.
#[derive(Clone)]
struct PayloadOperation {
    ledger: Arc<PayloadMemoryLedger>,
    operation: u64,
    cancellation: CancellationToken,
    kind: Kind,
}
impl PayloadOperation {
    fn checkpoint(&self) -> Result<(), PayloadMemoryError> {
        self.ledger.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.ledger.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if self.cancellation.is_cancelled() {
                return Err(PayloadMemoryError::Canceled);
            }
            if !state
                .operation(self.operation)
                .is_some_and(|operation| operation.open && operation.kind == self.kind)
            {
                return Err(PayloadMemoryError::Closed);
            }
            Ok(())
        })
    }
    fn reserve(&self, bytes: u64) -> Result<PayloadPermit, PayloadMemoryError> {
        self.reserve_scoped(bytes, 0)
    }
    fn reserve_scoped(
        &self,
        bytes: u64,
        ipc_bytes: u64,
    ) -> Result<PayloadPermit, PayloadMemoryError> {
        if ipc_bytes > bytes {
            return Err(PayloadMemoryError::Capacity);
        }
        self.ledger.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.ledger.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if self.cancellation.is_cancelled() {
                return Err(PayloadMemoryError::Canceled);
            }
            let current = state
                .operation(self.operation)
                .filter(|operation| operation.open && operation.kind == self.kind)
                .ok_or(PayloadMemoryError::Closed)?;
            if bytes > self.ledger.limit.saturating_sub(state.reserved) {
                return Err(PayloadMemoryError::Capacity);
            }
            let reserved = current
                .reserved
                .checked_add(bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            let leases = current
                .leases
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_add(bytes)
                .ok_or(PayloadMemoryError::Invariant)?;
            let lease_total = state
                .leases
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            let native_ipc = if let Some(native) = &current.native {
                let ipc = native
                    .ipc_reserved
                    .checked_add(ipc_bytes)
                    .ok_or(PayloadMemoryError::Invariant)?;
                if reserved > native.live || ipc > native.ipc {
                    return Err(PayloadMemoryError::Capacity);
                }
                Some(ipc)
            } else {
                if ipc_bytes != 0 {
                    return Err(PayloadMemoryError::Foreign);
                }
                None
            };
            if total > self.ledger.limit {
                return Err(PayloadMemoryError::Capacity);
            }
            let current = state
                .operation_mut(self.operation)
                .ok_or(PayloadMemoryError::Invariant)?;
            current.reserved = reserved;
            current.leases = leases;
            if let Some(ipc) = native_ipc {
                current
                    .native
                    .as_mut()
                    .ok_or(PayloadMemoryError::Invariant)?
                    .ipc_reserved = ipc;
            }
            state.reserved = total;
            state.leases = lease_total;
            state.peak = state.peak.max(total);
            Ok(())
        })?;
        Ok(PayloadPermit {
            ledger: self.ledger.clone(),
            operation: self.operation,
            kind: self.kind,
            bytes,
            ipc_bytes,
        })
    }
    fn validate_permit(&self, permit: &PayloadPermit) -> Result<(), PayloadMemoryError> {
        if !Arc::ptr_eq(&self.ledger, &permit.ledger)
            || self.operation != permit.operation
            || self.kind != permit.kind
        {
            return Err(PayloadMemoryError::Foreign);
        }
        self.checkpoint()
    }
    fn limit_bytes(&self) -> u64 {
        self.ledger.limit
    }
}

/// Original prior payment. Non-cloneable and inseparable from its operation.
/// Zero-byte permits still retain the operation's outstanding-owner slot.
/// A native model/error/encoded/control owner must keep this through last Drop.
#[must_use = "keep the original payload permit through the funded value's last Drop"]
struct PayloadPermit {
    ledger: Arc<PayloadMemoryLedger>,
    operation: u64,
    kind: Kind,
    bytes: u64,
    ipc_bytes: u64,
}
impl PayloadPermit {
    fn bytes(&self) -> u64 {
        self.bytes
    }
}
impl Drop for PayloadPermit {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // An interrupted producer destructor cannot establish physical
            // retirement of its original data/journal owner. Retain real debt.
            let _ = self
                .ledger
                .update::<()>(|_| Err(PayloadMemoryError::Invariant));
            return;
        }
        self.ledger
            .release(self.operation, self.bytes, self.ipc_bytes);
    }
}

/// A real retained projection owns this close capability only in its runtime.
pub(crate) struct ProjectionMemoryOwner {
    inner: PayloadMemoryOwner,
}
impl ProjectionMemoryOwner {
    pub(crate) fn context(&self) -> RetainedProjectionContext {
        RetainedProjectionContext {
            operation: self.inner.context.clone(),
        }
    }
}
#[derive(Clone)]
pub struct RetainedProjectionContext {
    operation: PayloadOperation,
}
impl RetainedProjectionContext {
    pub(crate) fn poison_original(&self) {
        let _ = self
            .operation
            .ledger
            .update::<()>(|_| Err(PayloadMemoryError::Invariant));
    }
    #[cfg(test)]
    pub(crate) fn test_release_observer(&self, observer: Option<fn()>) {
        *self.operation.ledger.test_release.lock().unwrap() = observer;
    }
    pub fn is_same_operation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.operation.ledger, &other.operation.ledger)
            && self.operation.operation == other.operation.operation
    }
    pub(crate) fn issued_permit(&self, permit: &RetainedProjectionPermit) -> bool {
        Arc::ptr_eq(&self.operation.ledger, &permit.inner.ledger)
            && self.operation.operation == permit.inner.operation
            && self.operation.kind == permit.inner.kind
    }

    pub fn checkpoint(&self) -> Result<(), PayloadMemoryError> {
        self.operation.checkpoint()
    }
    pub fn reserve(&self, bytes: u64) -> Result<RetainedProjectionPermit, PayloadMemoryError> {
        self.operation
            .reserve(bytes)
            .map(|inner| RetainedProjectionPermit { inner })
    }
    /// Exact caller Layout and IPC overlap compete in the SAME current/global
    /// ledger. An ordinary projection cannot borrow this native IPC dimension.
    pub fn reserve_native_layout(
        &self,
        layout: std::alloc::Layout,
        ipc_bytes: u64,
    ) -> Result<RetainedProjectionPermit, PayloadMemoryError> {
        self.operation
            .reserve_scoped(layout.size() as u64, ipc_bytes)
            .map(|inner| RetainedProjectionPermit { inner })
    }
    pub fn validate_permit(
        &self,
        permit: &RetainedProjectionPermit,
    ) -> Result<(), PayloadMemoryError> {
        self.operation.validate_permit(&permit.inner)
    }
    pub fn limit_bytes(&self) -> u64 {
        self.operation.limit_bytes()
    }
}
#[must_use = "retain the original projection permit through the funded value's last Drop"]
pub struct RetainedProjectionPermit {
    inner: PayloadPermit,
}
impl RetainedProjectionPermit {
    pub(crate) fn poison_original(&self) {
        let _ = self
            .inner
            .ledger
            .update::<()>(|_| Err(PayloadMemoryError::Invariant));
    }
    pub fn bytes(&self) -> u64 {
        self.inner.bytes()
    }
}

pub(crate) struct OpenResultMemoryOwner {
    _inner: PayloadMemoryOwner,
}
/// Issued only for the actual Open callback. It owns no Job/source authority.
/// The private timing Arc is the real dispatch identity, with no Job back-edge.
#[derive(Clone)]
pub struct OpenResultReceiver {
    operation: PayloadOperation,
    origin: Arc<crate::timing::WorkerStageTiming>,
}
impl OpenResultReceiver {
    pub(crate) fn native_identity(&self) -> (usize, u64) {
        (
            Arc::as_ptr(&self.operation.ledger) as usize,
            self.operation.operation,
        )
    }
    pub(crate) fn same_execution(&self, timing: &Arc<crate::timing::WorkerStageTiming>) -> bool {
        Arc::ptr_eq(&self.origin, timing)
    }
    pub fn checkpoint(&self) -> Result<(), PayloadMemoryError> {
        self.operation.checkpoint()
    }
    pub fn reserve(&self, bytes: u64) -> Result<OpenResultPermit, PayloadMemoryError> {
        self.operation
            .reserve(bytes)
            .map(|inner| OpenResultPermit { inner })
    }
    pub fn validate_permit(&self, permit: &OpenResultPermit) -> Result<(), PayloadMemoryError> {
        self.operation.validate_permit(&permit.inner)
    }
    pub fn limit_bytes(&self) -> u64 {
        self.operation.limit_bytes()
    }
    /// Same authoritative aggregate, including closed response owners; not RSS.
    pub fn memory_usage(&self) -> PayloadMemoryUsage {
        self.operation.ledger.usage()
    }
}
#[must_use = "retain the original receiver permit through the response owner's last Drop"]
pub struct OpenResultPermit {
    inner: PayloadPermit,
}
impl OpenResultPermit {
    pub fn bytes(&self) -> u64 {
        self.inner.bytes()
    }
}

// Existing projection callers retain their typed vocabulary. The core now
// serves two explicit issuers; an Open is never passed a projection context.
pub type ProjectionMemoryError = PayloadMemoryError;
pub type ProjectionMemoryUsage = PayloadMemoryUsage;
#[cfg(test)]
pub(crate) type ProjectionMemoryLedger = PayloadMemoryLedger;

#[cfg(test)]
mod tests;
