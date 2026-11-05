//! Original-paid Host connection bodies (ADR-0257).
//!
//! This invoice covers the two actual Arc allocations and the eight selected
//! native Mutex backends in ConnectionInner, plus newly allocated tracking.
//! It deliberately does not quote declarations' tree nodes, vector/string
//! backing, Tokio runtime, JobChannel, diagnostics, CancellationToken, or the
//! deep Tonic/h2 transport heap. Those owners require their own source hooks;
//! this API is neither transport admission nor a successful HDFS profile.
use super::{ConnectionInner, WorkerConnection, WorkerConnectionError as Error};
use std::{
    alloc::Layout,
    any::Any,
    mem::ManuallyDrop,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
    },
};

type Result<T> = std::result::Result<T, Error>;
const FAILURE: Error = Error::ProtocolFailure;

// A local `let value = *boxed` can retain the Box allocation until the end of
// its surrounding scope. This consuming function boundary ends the allocation
// owner BEFORE callers can destroy an original loan or its final Weak controls.
#[inline(never)]
#[allow(clippy::boxed_local)]
fn physically_unbox<T>(value: Box<T>) -> T {
    *value
}

/// Source-neutral ownership seam. Only an actual original-account implementation
/// can provide funding. An amount, identity echo or fixture implementation does
/// not qualify a production caller. The loan must not own a connection alias.
pub trait NativeHostBaseLoan: Send + 'static {
    fn poison_original(&self);
}
/// A real Core issuer checks its sealed original loan type and original identity
/// in matches; arbitrary caller booleans are not a native qualification.
pub trait NativeHostBasePayer {
    type Loan: NativeHostBaseLoan;
    fn check_current(&self) -> Result<()>;
    fn matches(&self, loan: &dyn Any) -> bool;
    fn reserve(&self, requested: Layout) -> Result<Self::Loan>;
}

trait Fee: Send {
    fn loan(&self) -> &dyn Any;
    fn poison(&self);
    fn release(self: Box<Self>) -> Option<Box<dyn Fee>>;
    fn next(&self) -> Option<&dyn Fee>;
}
struct OriginalFee<L: NativeHostBaseLoan> {
    next: Option<Box<dyn Fee>>,
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeHostBaseLoan> Fee for OriginalFee<L> {
    fn loan(&self) -> &dyn Any {
        &**self.loan.as_ref().expect("owned original loan")
    }
    fn poison(&self) {
        self.loan
            .as_ref()
            .expect("owned original loan")
            .poison_original();
    }
    fn release(self: Box<Self>) -> Option<Box<dyn Fee>> {
        // Consuming the Box physically deallocates its envelope before the loan.
        let mut value = physically_unbox(self);
        let next = value.next.take();
        let loan = value.loan.take().map(ManuallyDrop::into_inner);
        drop(value);
        drop(loan);
        next
    }
    fn next(&self) -> Option<&dyn Fee> {
        self.next.as_deref()
    }
}
impl<L: NativeHostBaseLoan> Drop for OriginalFee<L> {
    fn drop(&mut self) {
        // Unknown/panicking paths cannot run a loan destructor from inside its
        // still allocated Box. Explicit release unboxes first.
        if let Some(next) = self.next.take() {
            std::mem::forget(next);
        }
    }
}
struct Registry {
    _outer: Weak<WorkerConnection>,
    _inner: Weak<ConnectionInner>,
    fees: Option<Box<dyn Fee>>,
    fault: bool,
    // The existing, original-paid Registry is also the deferred-root link.
    // No new Box, list allocation, task or account is created on retirement.
    next_root: Option<NativeHostBaseOwner>,
}
impl Drop for Registry {
    fn drop(&mut self) {
        // A callback panic, unknown alias or ordinary Drop cannot return credit.
        // The explicit consuming path removes fees only after physical shells.
        if let Some(fees) = self.fees.take() {
            std::mem::forget(fees);
        }
        if let Some(next) = self.next_root.take() {
            std::mem::forget(next);
        }
    }
}
/// Ownership of the four ALREADY EXISTING native threads. Retaining their
/// JoinHandles adds neither a thread nor another channel/pool. Thread packet,
/// platform stack and scheduler backing remain separate named census obligations.
pub(super) struct NativeHostThreads {
    state: std::sync::Mutex<HostThreadState>,
}
struct HostThreadState {
    handles: [Option<std::thread::JoinHandle<()>>; 4],
    started: [bool; 4],
    closed: bool,
    fault: bool,
    joining: usize,
}
#[derive(Clone, Copy)]
pub(super) enum HostThreadRole {
    Control,
    Bulk,
    Jobs,
    Shutdown,
}
impl Default for NativeHostThreads {
    fn default() -> Self {
        Self {
            state: std::sync::Mutex::new(HostThreadState {
                handles: [None, None, None, None],
                started: [false; 4],
                closed: false,
                fault: false,
                joining: 0,
            }),
        }
    }
}
impl NativeHostThreads {
    pub(super) fn start(
        &self,
        role: HostThreadRole,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| FAILURE)?;
        let slot = match role {
            HostThreadRole::Control => 0,
            HostThreadRole::Bulk => 1,
            HostThreadRole::Jobs => 2,
            HostThreadRole::Shutdown => 3,
        };
        if state.closed || state.fault || state.started[slot] {
            return Err(Error::Conflict);
        }
        // This is the existing thread constructor, with its actual handle kept.
        // It does not create a replacement task or retry an earlier thread.
        state.started[slot] = true;
        state.handles[slot] = Some(std::thread::spawn(work));
        Ok(())
    }
    fn initialize_native_mutex(&self) -> Result<()> {
        drop(self.state.lock().map_err(|_| FAILURE)?);
        Ok(())
    }
    fn join_finished(&self) -> Result<bool> {
        let mut ready: [Option<std::thread::JoinHandle<()>>; 4] = [None, None, None, None];
        let pending = {
            let mut state = self.state.lock().map_err(|_| FAILURE)?;
            if state.fault {
                return Err(FAILURE);
            }
            for (handle, ready) in state.handles.iter_mut().zip(&mut ready) {
                if handle
                    .as_ref()
                    .is_some_and(std::thread::JoinHandle::is_finished)
                {
                    *ready = handle.take();
                }
            }
            let other_join_in_flight = state.joining != 0;
            state.joining = state
                .joining
                .checked_add(ready.iter().filter(|handle| handle.is_some()).count())
                .ok_or(FAILURE)?;
            state.handles.iter().any(Option::is_some) || other_join_in_flight
        };
        let joined = ready.iter().filter(|handle| handle.is_some()).count();
        let mut fault = false;
        for handle in ready.into_iter().flatten() {
            // is_finished is only readiness; actual join is the retirement fact.
            fault |= handle.join().is_err();
        }
        let mut state = self.state.lock().map_err(|_| FAILURE)?;
        state.joining = state.joining.checked_sub(joined).ok_or(FAILURE)?;
        state.fault |= fault;
        if state.fault {
            return Err(FAILURE);
        }
        Ok(!pending && state.joining == 0)
    }
    pub(super) fn close_and_join_until(&self, deadline: std::time::Instant) -> Result<()> {
        self.state.lock().map_err(|_| FAILURE)?.closed = true;
        loop {
            if self.join_finished()? {
                return Ok(());
            }
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return Err(Error::Conflict);
            };
            std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
        }
    }
}
impl WorkerConnection {
    /// Retain the already-existing shutdown RPC helper's actual handle. A
    /// sync_channel reply can precede its connection alias and thread teardown.
    pub(crate) fn start_host_shutdown_thread(
        &self,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<()> {
        self.inner
            .native_host_threads
            .start(HostThreadRole::Shutdown, work)
    }
    /// Called only by the real supervisor during its existing shutdown deadline,
    /// after stop cancellation/socket shutdown. It joins the actual native work;
    /// a process receipt, EOF or an empty handle count cannot substitute.
    pub(crate) fn close_host_threads_until(&self, deadline: std::time::Instant) -> Result<()> {
        // Take the actual channel owner before join, and release all locks;
        // the reader's final end/native retirement callbacks need these locks.
        let channel = self.inner.job_channel.lock().map_err(|_| FAILURE)?.take();
        let result = self
            .inner
            .native_host_threads
            .close_and_join_until(deadline);
        if result.is_err() {
            if let Some(channel) = channel {
                match self.inner.job_channel.lock() {
                    Ok(mut slot) if slot.is_none() => *slot = Some(channel),
                    _ => std::mem::forget(channel),
                }
            }
        } else {
            drop(channel);
        }
        result
    }
}

/// Inline metadata in the ordinary ConnectionInner. No HDFS Box, native mutex,
/// Weak, registry or fee allocation is created before first adoption.
pub(super) struct NativeHostBaseTracker {
    outer: AtomicUsize,
    busy: AtomicBool,
    registry: AtomicPtr<Registry>,
}
impl Default for NativeHostBaseTracker {
    fn default() -> Self {
        Self {
            outer: AtomicUsize::new(0),
            busy: AtomicBool::new(false),
            registry: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}
struct Access<'a>(&'a AtomicBool);
impl Drop for Access<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl NativeHostBaseTracker {
    fn enter(&self) -> Result<Access<'_>> {
        self.busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| Error::Conflict)?;
        Ok(Access(&self.busy))
    }
}
fn arc_layout<T>() -> Result<Layout> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| Error::CapacityExceeded)
}
fn invoice<L: NativeHostBaseLoan>() -> Result<Layout> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) {
        return Err(Error::FailedPrecondition);
    }
    let bytes = arc_layout::<WorkerConnection>()?
        .size()
        .checked_add(arc_layout::<ConnectionInner>()?.size())
        .and_then(|n| n.checked_add(Layout::new::<Registry>().size()))
        .and_then(|n| n.checked_add(Layout::new::<OriginalFee<L>>().size()))
        .and_then(|n| n.checked_add(8 * Layout::new::<libc::pthread_mutex_t>().size()))
        .ok_or(Error::CapacityExceeded)?;
    Layout::from_size_align(bytes, std::mem::align_of::<usize>())
        .map_err(|_| Error::CapacityExceeded)
}
impl WorkerConnection {
    /// Exact body/header/control invoice for this concrete original loan type.
    /// Does not allocate, authorize use, or cover any of the listed deep heaps.
    pub fn host_native_base_layout<L: NativeHostBaseLoan>() -> Result<Layout> {
        invoice::<L>()
    }

    /// Adopt existing ordinary connection bodies before this original's first
    /// HDFS-owned native use. Every different original pays the full invoice;
    /// repeated use by the SAME genuine original needs no additional quota.
    pub fn adopt_host_native_base<P: NativeHostBasePayer>(&self, payer: &P) -> Result<()> {
        payer.check_current()?;
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        let outer = tracker.outer.load(Ordering::Acquire);
        if outer == 0 {
            return Err(Error::FailedPrecondition);
        }
        let pointer = tracker.registry.load(Ordering::Acquire);
        if !pointer.is_null() {
            // Access is exclusive; this borrowed connection keeps the root live.
            let registry = unsafe { &*pointer };
            if registry.fault {
                return Err(FAILURE);
            }
            let mut next = registry.fees.as_deref();
            while let Some(fee) = next {
                if payer.matches(fee.loan()) {
                    return Ok(());
                }
                next = fee.next();
            }
        }
        // No native Weak/Box/mutex initialization occurs before actual payment.
        let loan = payer.reserve(invoice::<P::Loan>()?)?;
        // Admission can close while the genuine original reservation waited.
        // No HDFS constructor/use occurred yet, so this unused inline loan can
        // retire without ever publishing a weak/header/control owner.
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        payer.check_current()?;
        let mut fee = Box::new(OriginalFee {
            next: None,
            loan: Some(ManuallyDrop::new(loan)),
        });
        let pointer = if pointer.is_null() {
            // The binding is written only by the actual non-HDFS StartedWorker
            // owner. It retains this exact Arc throughout all borrowed uses.
            let root =
                ManuallyDrop::new(unsafe { Arc::from_raw(outer as *const WorkerConnection) });
            let registry = Box::new(Registry {
                _outer: Arc::downgrade(&root),
                _inner: Arc::downgrade(&self.inner),
                fees: None,
                fault: false,
                next_root: None,
            });
            let pointer = Box::into_raw(registry);
            tracker.registry.store(pointer, Ordering::Release);
            pointer
        } else {
            pointer
        };
        let registry = unsafe { &mut *pointer };
        fee.next = registry.fees.take();
        registry.fees = Some(fee);
        // Failure/poison retains the original loan already placed in the
        // independent keeper. Every selected lazy backend is paid first.
        registry.fault = true;
        let initialize = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(self.inner.control.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk.lock().map_err(|_| FAILURE)?);
            drop(self.inner.control_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.policies.lock().map_err(|_| FAILURE)?);
            drop(self.inner.descriptors.lock().map_err(|_| FAILURE)?);
            drop(self.inner.job_channel.lock().map_err(|_| FAILURE)?);
            self.inner.native_host_threads.initialize_native_mutex()?;
            Ok::<(), Error>(())
        }));
        if !matches!(initialize, Ok(Ok(()))) {
            for_each_fee(registry, |fee| fee.poison());
            return Err(FAILURE);
        }
        // The registry-wide fault is cleared only for this successful initial
        // construction attempt, never after an earlier failure.
        registry.fault = false;
        Ok(())
    }
}
fn for_each_fee(registry: &Registry, mut callback: impl FnMut(&dyn Fee)) {
    let mut next = registry.fees.as_deref();
    while let Some(fee) = next {
        callback(fee);
        next = fee.next();
    }
}

/// The real StartedWorker's root, outside Source/Job/accounts. It replaces the
/// existing outer Arc owner; it introduces no new ordinary allocation or task.
pub(crate) struct NativeHostBaseOwner {
    root: Option<Arc<WorkerConnection>>,
}
impl NativeHostBaseOwner {
    pub(crate) fn new_non_hdfs(connection: WorkerConnection) -> Result<Self> {
        let root = Arc::new(connection);
        // Unknown/pre-owned origins refuse adoption; never overwrite a binding.
        root.inner
            .native_host_base
            .outer
            .compare_exchange(
                0,
                Arc::as_ptr(&root) as usize,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| Error::FailedPrecondition)?;
        Ok(Self { root: Some(root) })
    }
    pub(crate) fn alias(&self) -> Arc<WorkerConnection> {
        self.root
            .as_ref()
            .expect("live supervised Host root")
            .clone()
    }
    pub(crate) fn is_present(&self) -> bool {
        self.root.is_some()
    }
    pub(crate) fn take_after_stop(&mut self) -> Option<Self> {
        if self.root.is_none() || self.try_retire().is_ok() {
            return None;
        }
        let root = self.root.as_ref()?;
        if root
            .inner
            .native_host_base
            .registry
            .load(Ordering::Acquire)
            .is_null()
        {
            // An unknown in-flight first adoption owns no paid link yet. Keep
            // its actual root rather than allocate an unfunded retirement node.
            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
            None
        } else {
            Some(Self {
                root: self.root.take(),
            })
        }
    }
    fn replace_next(
        &self,
        next: Option<Self>,
    ) -> std::result::Result<Option<Self>, (Error, Option<Self>)> {
        let Some(root) = self.root.as_ref() else {
            return Err((FAILURE, next));
        };
        let tracker = &root.inner.native_host_base;
        let access = match tracker.enter() {
            Ok(access) => access,
            Err(error) => return Err((error, next)),
        };
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err((FAILURE, next));
        }
        let registry = unsafe { &mut *pointer };
        let previous = std::mem::replace(&mut registry.next_root, next);
        drop(access);
        Ok(previous)
    }
    fn try_retire(&mut self) -> Result<()> {
        let root = self.root.as_ref().ok_or(FAILURE)?;
        // Joining occurs outside the fee gate and every channel/account lock.
        if !root.inner.native_host_threads.join_finished()? {
            return Err(Error::Conflict);
        }
        let tracker = &root.inner.native_host_base;
        let access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            // A surviving by-value ordinary connection clone must never adopt
            // through the old outer pointer after its real owner disappears.
            tracker.outer.store(0, Ordering::Release);
            drop(access);
            drop(self.root.take());
            return Ok(());
        }
        let registry = unsafe { &*pointer };
        if registry.fault
            || registry.next_root.is_some()
            || Arc::strong_count(root) != 1
            || Arc::weak_count(root) != 1
            || Arc::strong_count(&root.inner) != 1
            || Arc::weak_count(&root.inner) != 1
        {
            return Err(Error::Conflict);
        }
        // With no external strong/Weak alias, no concurrent native caller can
        // manufacture another alias. try_unwrap supplies the consuming proof.
        drop(access);
        let root = self.root.take().ok_or(FAILURE)?;
        let value = match Arc::try_unwrap(root) {
            Ok(value) => value,
            Err(root) => {
                self.root = Some(root);
                return Err(Error::Conflict);
            }
        };
        let registry = unsafe { Box::from_raw(pointer) };
        let value = ManuallyDrop::new(value);
        // WorkerConnection's only owning field; its Drop cannot run before we
        // detach the registry and consume this exact inner Arc.
        let inner = unsafe { std::ptr::read(&value.inner) };
        inner
            .native_host_base
            .registry
            .store(std::ptr::null_mut(), Ordering::Release);
        let inner = match Arc::try_unwrap(inner) {
            Ok(inner) => inner,
            Err(inner) => {
                std::mem::forget(inner);
                std::mem::forget(registry);
                return Err(FAILURE);
            }
        };
        // Native Mutex backends and the original owning fields are destroyed.
        // Deep shared heap owners are expressly outside this body invoice.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(inner))).is_err() {
            for_each_fee(&registry, |fee| fee.poison());
            return Err(FAILURE);
        }
        // Unbox before returning any original fee. Then consume both final Weak
        // controls: only these drops physically free the actual Arc shells.
        let mut registry = physically_unbox(registry);
        let fees = registry.fees.take();
        drop(registry);
        let mut next = fees;
        while let Some(fee) = next {
            next = fee.release();
        }
        Ok(())
    }
}
impl std::ops::Deref for NativeHostBaseOwner {
    type Target = WorkerConnection;
    fn deref(&self) -> &Self::Target {
        self.root.as_deref().expect("live supervised Host root")
    }
}
impl Drop for NativeHostBaseOwner {
    fn drop(&mut self) {
        if self.try_retire().is_err() {
            // Unknown detached monitor/result/Job aliases retain real debt and
            // the real keeper root. EOF, ACK and process reap cannot refund it.
            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

/// Inline head retained by the existing per-plugin supervisor entry. Links
/// occupy each actual pre-paid Registry; this introduces no allocation or task.
/// It owns actual roots outside Accounts, Sources and the connections they pay.
#[derive(Default)]
pub(crate) struct NativeHostPendingRoots {
    head: Option<NativeHostBaseOwner>,
}
impl NativeHostPendingRoots {
    pub(crate) fn is_empty(&self) -> bool {
        self.head.is_none()
    }
    pub(crate) fn retain(&mut self, owner: NativeHostBaseOwner) {
        let next = self.head.take();
        match owner.replace_next(next) {
            Ok(None) => self.head = Some(owner),
            Ok(Some(unexpected)) => {
                // Private invariant failure preserves every actual root/debt.
                std::mem::forget(unexpected);
                std::mem::forget(owner);
            }
            Err((_error, next)) => {
                self.head = next;
                std::mem::forget(owner);
            }
        }
    }
    pub(crate) fn retry_physical_retirement(&mut self) {
        while let Some(mut owner) = self.head.take() {
            let next = match owner.replace_next(None) {
                Ok(next) => next,
                Err((_error, _)) => {
                    self.head = Some(owner);
                    return;
                }
            };
            let attempted =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| owner.try_retire()));
            match attempted {
                Ok(Ok(())) => self.head = next,
                Ok(Err(_)) => {
                    match owner.replace_next(next) {
                        Ok(None) => self.head = Some(owner),
                        Ok(Some(unexpected)) => {
                            std::mem::forget(unexpected);
                            std::mem::forget(owner);
                        }
                        Err((_error, next)) => {
                            self.head = next;
                            std::mem::forget(owner);
                        }
                    }
                    // Busy preserves ALL later roots and their original debt.
                    return;
                }
                Err(_) => {
                    if owner.is_present() {
                        // No consumed-pointer replay after a callback unwind.
                        match owner.replace_next(next) {
                            Ok(None) => self.head = Some(owner),
                            Ok(Some(unexpected)) => {
                                std::mem::forget(unexpected);
                                std::mem::forget(owner);
                            }
                            Err((_error, next)) => {
                                self.head = next;
                                std::mem::forget(owner);
                            }
                        }
                    } else {
                        self.head = next;
                    }
                    return;
                }
            }
        }
    }
    pub(crate) fn append(&mut self, mut other: Self) {
        // Move actual nodes using their existing paid links. No allocation,
        // re-charge, quota or account is created by moving supervisor ownership.
        while let Some(owner) = other.head.take() {
            match owner.replace_next(None) {
                Ok(next) => {
                    other.head = next;
                    self.retain(owner);
                }
                Err((_error, _)) => {
                    std::mem::forget(owner);
                    return;
                }
            }
        }
    }
}
impl Drop for NativeHostPendingRoots {
    fn drop(&mut self) {
        // Unknown owner loss never silently returns fees from still-live roots.
        if let Some(head) = self.head.take() {
            std::mem::forget(head);
        }
    }
}
